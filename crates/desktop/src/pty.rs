//! Pseudo-terminals, written directly against the OS: `openpty` + `setsid` on Unix, ConPTY
//! (`CreatePseudoConsole`) on Windows. A [`Pty`] runs one program with a terminal of its own,
//! hands its output to a callback and takes keyboard input and size changes.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{channel, Sender};

pub struct Spawn<'a> {
    pub program: &'a Path,
    pub args: &'a [OsString],
    pub cwd: &'a Path,
    pub env: &'a [(OsString, OsString)],
    pub rows: u16,
    pub cols: u16,
}

pub struct Pty {
    /// Keyboard input, written by a thread of its own: a write blocks while the program (or
    /// ConPTY) is not reading, and that must never hold up the caller (the window's thread).
    input: Sender<Vec<u8>>,
    sys: sys::Handle,
}

impl Pty {
    /// Starts the program. `on_output` gets its output, split on UTF-8 boundaries, from a reader
    /// thread; `on_exit` gets the exit code once it ends and its output is drained.
    pub fn spawn(sp: &Spawn, on_output: impl FnMut(String) + Send + 'static, on_exit: impl FnOnce(i32) + Send + 'static) -> std::io::Result<Pty> {
        let (sys, reader, writer, waiter) = sys::spawn(sp)?;
        let reader_thread = std::thread::spawn(move || pump(reader, on_output));
        std::thread::spawn(move || {
            let code = waiter();
            let _ = reader_thread.join();
            on_exit(code);
        });
        let (input, rx) = channel::<Vec<u8>>();
        let mut writer = writer;
        std::thread::spawn(move || {
            for data in rx {
                if writer.write_all(&data).and_then(|_| writer.flush()).is_err() {
                    break;
                }
            }
        });
        Ok(Pty { input, sys })
    }
    /// Queues keyboard input for the program; returns at once.
    pub fn write(&self, data: &[u8]) {
        let _ = self.input.send(data.to_vec());
    }
    pub fn resize(&self, rows: u16, cols: u16) {
        sys::resize(&self.sys, rows.max(1), cols.max(2));
    }
    /// Ends the program (closing a tab or pane).
    pub fn kill(&self) {
        sys::kill(&self.sys);
    }
}

fn pump(mut r: Box<dyn Read + Send>, mut out: impl FnMut(String)) {
    let mut buf = [0u8; 16384];
    let mut pending: Vec<u8> = vec![];
    loop {
        let n = match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        pending.extend_from_slice(&buf[..n]);
        // Only whole UTF-8 characters go out; a split one waits for the next read.
        let cut = match std::str::from_utf8(&pending) {
            Ok(_) => pending.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => pending.len(),
        };
        if cut > 0 {
            let chunk: Vec<u8> = pending.drain(..cut).collect();
            out(String::from_utf8_lossy(&chunk).into_owned());
        }
    }
    if !pending.is_empty() {
        out(String::from_utf8_lossy(&pending).into_owned());
    }
}

#[cfg(unix)]
mod sys {
    use super::Spawn;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    pub struct Handle {
        master: RawFd,
        pid: i32,
    }

    pub type Parts = (Handle, Box<dyn Read + Send>, Box<dyn Write + Send>, Box<dyn FnOnce() -> i32 + Send>);

    pub fn spawn(sp: &Spawn) -> std::io::Result<Parts> {
        let (mut master, mut slave) = (0, 0);
        let ws = libc::winsize { ws_row: sp.rows, ws_col: sp.cols, ws_xpixel: 0, ws_ypixel: 0 };
        if unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &ws) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let master_fd = unsafe { OwnedFd::from_raw_fd(master) };
        let slave_fd = unsafe { OwnedFd::from_raw_fd(slave) };
        unsafe { libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC) };
        let mut cmd = Command::new(sp.program);
        cmd.args(sp.args).current_dir(sp.cwd);
        for (k, v) in sp.env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::from(slave_fd.try_clone()?)).stdout(Stdio::from(slave_fd.try_clone()?)).stderr(Stdio::from(slave_fd.try_clone()?));
        unsafe {
            cmd.pre_exec(|| {
                // A new session whose controlling terminal is the pty, default signal handling.
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                for s in [libc::SIGINT, libc::SIGQUIT, libc::SIGTSTP, libc::SIGTTIN, libc::SIGTTOU, libc::SIGCHLD, libc::SIGPIPE, libc::SIGHUP, libc::SIGTERM] {
                    libc::signal(s, libc::SIG_DFL);
                }
                let mut set: libc::sigset_t = std::mem::zeroed();
                libc::sigemptyset(&mut set);
                libc::sigprocmask(libc::SIG_SETMASK, &set, std::ptr::null_mut());
                Ok(())
            });
        }
        let mut child = cmd.spawn()?;
        drop(slave_fd);
        let pid = child.id() as i32;
        let reader = File::from(master_fd.try_clone()?);
        let writer = File::from(master_fd.try_clone()?);
        let raw = master_fd.as_raw_fd();
        std::mem::forget(master_fd); // kept open for resize; closed with the process
        let waiter = Box::new(move || {
            let st = child.wait().ok();
            use std::os::unix::process::ExitStatusExt;
            st.map(|s| s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0))).unwrap_or(1)
        });
        Ok((Handle { master: raw, pid }, Box::new(reader), Box::new(writer), waiter))
    }

    pub fn resize(h: &Handle, rows: u16, cols: u16) {
        let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
        unsafe { libc::ioctl(h.master, libc::TIOCSWINSZ, &ws) };
    }

    pub fn kill(h: &Handle) {
        unsafe {
            libc::kill(-h.pid, libc::SIGHUP);
            libc::kill(h.pid, libc::SIGHUP);
        }
    }
}

#[cfg(windows)]
mod sys {
    use super::Spawn;
    use std::ffi::{c_void, OsStr};
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Console::{ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, COORD, HPCON};
    use windows_sys::Win32::System::Pipes::CreatePipe;
    use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE};
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess, InitializeProcThreadAttributeList, ResumeThread, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
        EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    };

    /// Raw handles shared between threads; ConPTY handles are thread-safe.
    #[derive(Clone, Copy)]
    struct H(HANDLE);
    unsafe impl Send for H {}
    unsafe impl Sync for H {}

    pub struct Handle {
        hpc: std::sync::Arc<std::sync::Mutex<Option<HpcBox>>>,
        process: H,
        /// Every process the shell starts (Claude Code and what it runs) is in this job, so
        /// closing the tab ends all of them; and so does the app going away (kill on close).
        job: Option<H>,
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            if let Some(j) = self.job {
                unsafe { CloseHandle(j.0) };
            }
        }
    }
    struct HpcBox(HPCON);
    unsafe impl Send for HpcBox {}

    pub type Parts = (Handle, Box<dyn Read + Send>, Box<dyn Write + Send>, Box<dyn FnOnce() -> i32 + Send>);

    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }

    /// Quotes one argument for `CreateProcessW`'s command line (the MSVC/argv rules).
    fn quote(arg: &OsStr) -> Vec<u16> {
        let s: Vec<u16> = arg.encode_wide().collect();
        let needs = s.is_empty() || s.iter().any(|&c| c == ' ' as u16 || c == '\t' as u16 || c == '"' as u16);
        if !needs {
            return s;
        }
        let mut out = vec!['"' as u16];
        let mut bs = 0;
        for &c in &s {
            if c == '\\' as u16 {
                bs += 1;
                continue;
            }
            if c == '"' as u16 {
                out.extend(std::iter::repeat('\\' as u16).take(bs * 2 + 1));
            } else {
                out.extend(std::iter::repeat('\\' as u16).take(bs));
            }
            bs = 0;
            out.push(c);
        }
        out.extend(std::iter::repeat('\\' as u16).take(bs * 2));
        out.push('"' as u16);
        out
    }

    pub fn spawn(sp: &Spawn) -> std::io::Result<Parts> {
        unsafe {
            let (mut in_r, mut in_w, mut out_r, mut out_w): (HANDLE, HANDLE, HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if CreatePipe(&mut in_r, &mut in_w, std::ptr::null(), 0) == 0 || CreatePipe(&mut out_r, &mut out_w, std::ptr::null(), 0) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let mut hpc: HPCON = 0;
            // Passthrough (Windows 11 24H2+): the program's VT output comes through as written,
            // in order, instead of being re-rendered by conhost. Older systems refuse the flag.
            const PSEUDOCONSOLE_PASSTHROUGH_MODE: u32 = 0x8;
            let size = COORD { X: sp.cols as i16, Y: sp.rows as i16 };
            let mut hr = if std::env::var_os("TERMINDOWS_NO_PASSTHROUGH").is_some() { -1 } else { CreatePseudoConsole(size, in_r, out_w, PSEUDOCONSOLE_PASSTHROUGH_MODE, &mut hpc) };
            if hr < 0 {
                hr = CreatePseudoConsole(size, in_r, out_w, 0, &mut hpc);
            }
            CloseHandle(in_r);
            CloseHandle(out_w);
            if hr < 0 {
                return Err(std::io::Error::from_raw_os_error(hr));
            }

            let mut size = 0usize;
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
            let mut attrs = vec![0u8; size];
            let list = attrs.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
            if InitializeProcThreadAttributeList(list, 1, 0, &mut size) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            if UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize, hpc as *const c_void, std::mem::size_of::<HPCON>(), std::ptr::null_mut(), std::ptr::null()) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let mut si: STARTUPINFOEXW = std::mem::zeroed();
            si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            // No inherited std handles: the pseudo console is the program's console.
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            si.lpAttributeList = list;

            let mut cmdline = quote(sp.program.as_os_str());
            for a in sp.args {
                cmdline.push(' ' as u16);
                cmdline.extend(quote(a));
            }
            cmdline.push(0);
            // Environment block: ours, with the overrides.
            let mut vars: Vec<(OsString, OsString)> = std::env::vars_os().filter(|(k, _)| !sp.env.iter().any(|(o, _)| o.eq_ignore_ascii_case(k))).collect();
            vars.extend(sp.env.iter().cloned());
            vars.sort_by(|a, b| a.0.to_ascii_uppercase().cmp(&b.0.to_ascii_uppercase()));
            let mut env: Vec<u16> = vec![];
            for (k, v) in &vars {
                env.extend(k.encode_wide());
                env.push('=' as u16);
                env.extend(v.encode_wide());
                env.push(0);
            }
            env.push(0);
            let cwd = wide(sp.cwd.as_os_str());
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            // Started suspended, so it is in its job before it can start anything.
            let ok = CreateProcessW(
                std::ptr::null(),
                cmdline.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
                env.as_ptr() as *const c_void,
                cwd.as_ptr(),
                &si.StartupInfo,
                &mut pi,
            );
            DeleteProcThreadAttributeList(list);
            if ok == 0 {
                let e = std::io::Error::last_os_error();
                ClosePseudoConsole(hpc);
                return Err(e);
            }
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let job = if job.is_null() {
                None
            } else {
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const c_void, std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
                if AssignProcessToJobObject(job, pi.hProcess) == 0 {
                    CloseHandle(job);
                    None
                } else {
                    Some(H(job))
                }
            };
            ResumeThread(pi.hThread);
            CloseHandle(pi.hThread);
            let reader = File::from_raw_handle(out_r as _);
            let writer = File::from_raw_handle(in_w as _);
            let hpc = std::sync::Arc::new(std::sync::Mutex::new(Some(HpcBox(hpc))));
            let process = H(pi.hProcess);
            let hpc2 = hpc.clone();
            let waiter = Box::new(move || {
                let p = process;
                let mut code = 1u32;
                if WaitForSingleObject(p.0, INFINITE) == WAIT_OBJECT_0 {
                    GetExitCodeProcess(p.0, &mut code);
                }
                // Closing the pseudo console ends the output pipe, so the reader finishes. It can
                // take a while (it waits for conhost): never while holding the lock resize takes.
                let h = hpc2.lock().unwrap().take();
                if let Some(h) = h {
                    ClosePseudoConsole(h.0);
                }
                code as i32
            });
            Ok((Handle { hpc, process, job }, Box::new(reader), Box::new(writer), waiter))
        }
    }

    use std::ffi::OsString;

    pub fn resize(h: &Handle, rows: u16, cols: u16) {
        if let Some(p) = h.hpc.lock().unwrap().as_ref() {
            unsafe { ResizePseudoConsole(p.0, COORD { X: cols as i16, Y: rows as i16 }) };
        }
    }

    /// Ends the shell and everything it started.
    pub fn kill(h: &Handle) {
        unsafe {
            match h.job {
                Some(j) => {
                    TerminateJobObject(j.0, 1);
                }
                None => {
                    TerminateProcess(h.process.0, 1);
                }
            }
        }
    }
}
