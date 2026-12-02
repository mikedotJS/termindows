# termindows

Interactive mock-up of a **zsh terminal for Windows**: a Windows 11 / Windows Terminal window, Catppuccin Mocha (dark) and Latte (light) themes, Warp-style command blocks, a rounded powerline prompt, autosuggestions, syntax highlighting, Tab completion, a command palette, a Settings page, Claude Code in a tab (the real one in the desktop app, a scripted session in the web demo), split panes, a right-click menu with paste safety, and a first-launch setup wizard.

Grid: every size is a multiple of 4px. Shell rows are 20px (Cascadia Code 14/20) and the chrome uses 12/16. Tab row 40px, tabs 32px, caption buttons 46px, status bar 24px, taskbar 48px. Settings cards follow the WinUI SettingsCard defaults (min height 68px, padding 16px, 20px icon with a 20px gap, 4px between cards).

## Built in Rust

The app is written in Rust and compiled to WebAssembly. The page only carries the stylesheet; the window skeleton, the shell, tabs and panes, Claude Code, settings, the paste guard, the setup wizard and every timer-driven motion live in `crates/ui`.

```
crates/ui      termindows-ui: the app (wasm-bindgen + web-sys), one module per feature
crates/serve   termindows-serve: tiny std-only static file server
crates/desktop termindows: the desktop app (native frameless window, system WebView, dist/ embedded)
crates/vt      termindows-vt: the terminal emulator (from scratch, no dependencies)
web/           index.html (head + module loader) and style.css
reference/     the original HTML/JS mock-up, kept as the pixel reference
tests/pixel.js pixel + motion parity harness (Playwright)
tests/terminal.js the real terminal against the mock-up, pixel for pixel
```

Build and run (needs the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` matching `Cargo.lock`):

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
./build.sh                                     # → dist/
cargo run -p termindows-serve --release -- dist 8080   # http://127.0.0.1:8080
```

### Desktop app (Windows .exe)

`crates/desktop` wraps the same UI in a native window with [tao](https://crates.io/crates/tao) and [wry](https://crates.io/crates/wry): WebView2 (Chromium) on Windows, WebKitGTK on Linux. `dist/` is embedded in the binary and served through a custom protocol, so there is no server or port. In the app the mock desktop and taskbar are gone: the window is frameless, the tab row is the title bar (drag, double-click to maximize) and the caption buttons minimize, maximize and close the real window.

```sh
./build-desktop.sh            # native binary: target/release/termindows
./build-desktop.sh windows    # from Linux: dist-windows/termindows-windows-x64.zip (needs gcc-mingw-w64-x86-64)
```

**Install on Windows:** run `termindows-setup.exe` (built by `./build-desktop.sh windows`, and by the Windows CI as the `termindows-setup` artifact). It installs Termindows in Program Files with a Start menu entry (desktop shortcut optional) and an uninstaller in Settings > Apps, installs the WebView2 runtime if it is missing, and, when zsh is not there yet, downloads MSYS2 into `C:\msys64` and installs zsh in it. CI runs it silently (`/S`) on a machine without MSYS2, then the installed app, then the uninstaller. The app keeps its WebView2 profile in `%LOCALAPPDATA%\Termindows`.

**Nothing in the desktop app is a mock-up.** Each tab runs its profile's command line in its folder (zsh with the integration; PowerShell, cmd or anything else on its own screen; a program that is missing says so). Settings live in a real `settings.json` (`%LOCALAPPDATA%\Termindows`, or the XDG config folder), read at start, written on save, and applied at once when edited elsewhere. The setup wizard finds what is really installed and runs real steps (oh-my-zsh, dotfiles, PowerShell history and aliases, a managed section of `~/.zshrc`, File Explorer's "Open in Termindows", launch at sign-in). Every setting acts: launch at sign-in (Run key / XDG autostart), tabs from the previous session, launch mode, launch size and centering, copy as text or text + HTML with colors, double-click word delimiters, Ctrl+Tab in most-recently-used or tab order, always show tabs, software rendering, F11 full screen, paste from the system clipboard. The mock-up's settings with nothing real behind them (default terminal, new-instance behavior, acrylic tab row, graphics API, full repaint, focus mode) are not offered in the app; the web demo, which has no shell, keeps the mock-up's simulation.

**Releases and auto-update:** when the version in `crates/desktop/Cargo.toml` has no GitHub release yet, the Windows CI publishes `v<version>` with the installer it tested. The installed app checks the latest release a few seconds after it starts (`crates/desktop/src/update.rs`, through Windows' own `curl.exe`); when it is newer, it downloads the installer in the background and the status bar offers **Restart to update**, which runs the installer silently (`/S /RUN`) and starts the new version. `TERMINDOWS_NO_UPDATE=1` turns the check off. CI tests the whole loop: a newer release announced, the download, the silent install, the restart.

The Windows zip holds `termindows.exe` and `WebView2Loader.dll` (keep them side by side). WebView2 ships with Windows 10/11; on an older system install the Evergreen WebView2 Runtime.

App icon: `assets/icons/a-prompt-*.svg` (a 1024 master and a 32 px master for 16-32 px; `build.py` draws them). `node assets/icons/export.js` writes `crates/desktop/icons/termindows.ico` (10 sizes, 16-256), embedded in the exe with its version info by `crates/desktop/build.rs`, the window icon used on Linux, and the web build's favicon.

#### A real terminal behind it

In the app every terminal pane is a real terminal, written from scratch for termindows:

- `crates/vt`: the emulator. A VT500/xterm parser (C0, ESC, CSI, OSC, DCS skipped, DEC line drawing) driving a grid with scrollback, the alternate screen, scrolling regions, insert/delete, pending wrap, wide and combining characters, SGR colours (16, 256, 24-bit) and the replies programs ask for (cursor position, device attributes). No dependencies; `cargo test -p termindows-vt`.
- `crates/desktop/src/pty.rs`: the pseudo-terminal, straight on the OS: `openpty` + `setsid` on Linux/macOS, ConPTY (`CreatePseudoConsole`) on Windows.
- `crates/desktop/src/shell.rs`: one interactive login zsh per pane (`C:\msys64\usr\bin\zsh.exe` on Windows, then MSYS2 or Git bash; `TERMINDOWS_SHELL` overrides). `ZDOTDIR` points at termindows' startup files, which load the user's own `.zshenv`, `.zprofile`, `.zshrc` and `.zlogin` first (plugins, aliases, functions, options, history file), then add two hooks that print private OSC marks (`6973;C` when a command starts, `6973;D;code;ms;home;pwd` before the next prompt).

The UI keeps the mock-up's line editor, prompt and blocks: Enter sends the line to zsh (as a bracketed paste), the marks cut zsh's output into the block under the prompt, with the real exit code, duration, folder and git branch. While a command runs the keyboard goes to it (Ctrl+C, Ctrl+Z, `read`, REPLs, passwords); full-screen programs (vim, less, htop) get the whole pane; lines the terminal wrapped are joined so the page wraps them like the mock-up. Shell state lives in the shell, so `export`, `alias`, functions, `cd -`, `!!`, jobs and `fg` all behave as in any terminal.

Tab runs zsh's own completion system (compsys): a zle widget lets `compadd` collect the matches and sends them back, and the mock-up's menu shows them. zsh's own prompt is left empty on purpose: termindows draws the mock-up's prompt, and the line editor's cursor tells where each command's output ends whatever order ConPTY delivers bytes in. If a startup file stops to ask something, the pane shows the terminal screen after 2.5 s so it can be answered.

`tests/realzsh.js` runs the UI against a **real zsh** through `termindows-host` (the same host over stdin/stdout): `pixel` compares the mock-up with a real zsh in a HOME holding the mock-up's files (24/24 identical, motion frames included; only the duration is pinned to the simulation's 3 ms), `func` drives 49 real commands (builtins, expansions, history, heredocs, `read`, signals and jobs, colours, long output, Tab completion, vim, less, top, nano, man, a Python REPL, `exit`). Both run in CI on Linux and on Windows (MSYS2 zsh under ConPTY). Both jobs also run **zsh's own test suite** (64 `.ztst` scripts covering the grammar, every builtin, expansions, jobs, zle and modules). `tests/zsh-suite.sh` runs each script on its own under a time limit, once in a plain pseudo-terminal and once typed into termindows; every script must get the same result in both, and a script that times out fails the job.

- Linux: Ubuntu's zsh 5.9 built from its sources, `make check` per script. 64 ok, 0 failed, 0 skipped, in both.
- Windows: MSYS2's own zsh 5.9.2 (the shell termindows runs there) against the Test/ scripts of its source package (upstream 5.9.2 + MSYS2's patches), split over 20 parallel jobs; the reference run outside termindows is cached per zsh version. Every script gets the same result inside and outside termindows: 44 ok, 13 failed, 3 skipped, 5 timed out, in both. The failures and hangs are zsh's own under MSYS2/Cygwin (Windows permission bits for `chmod`/setgid tests, job-control and `zpty` behaviour, a module lookup from the copied binary), present without termindows too; the 5 `zpty` hangs keep that job red.

`tests/terminal.js` checks that this rendering does not drift from the mock-up: page A runs the simulation, page B the same build in app mode with a fake host that plays the bytes zsh and the integration write; after every command (and at six instants of the block's entrance animation) the two terminal areas must be identical, pixel for pixel. The Windows workflow (`.github/workflows/windows.yml`) builds natively, runs both pixel suites on Windows, then starts `termindows.exe` with MSYS2 zsh and a `.zshrc`, types into it and keeps screenshots.

### Pixel and motion parity

`tests/pixel.js` plays the same scenarios on `reference/index.html` and on the Rust build, under a frozen clock (`page.clock`) and a seeded `Math.random`, and compares every capture pixel by pixel: the opening window, the Claude Code flow tick by tick (spinner every 120 ms, permission prompts, background pane), zsh editing, every Settings page, the palette, menus and panes, the paste guard (lines sent 350 ms apart), the setup wizard's install steps, CSS transitions frozen mid-flight, light theme and phone width. It also compares the timer schedule (every `setTimeout`/`setInterval`, its delay and the random draw it follows) and the scroll/focus state after each step.

```sh
cargo run -p termindows-serve --release -- . 8765 &   # serves reference/ and dist/
node tests/pixel.js                                    # PROBE=1 / TRACE=1 for state and timer traces
```

The harness is strict: every frame must match on its first capture. Web fonts are served from an in-process cache so both pages get the same bytes at the same moment, Chromium runs with deterministic software raster, and a warm-up page is thrown away first. `SELF=1` compares the reference with itself and `RR=1` the Rust build with itself; `RETRY=1` replays a failing scenario once on an overloaded machine.

## Using it

Open the app, then type `help`.

- `Tab`: complete (menu when there are several matches) · `→`: accept the grey suggestion
- `↑` / `↓`: history · `Ctrl+L`: clear · `Ctrl+C`: cancel the line
- Theme: System / Light / Dark switcher in the status bar, in the palette, in Settings, or `theme light|dark|system` (remembered; "System" follows the OS setting)
- `Ctrl+Shift+P`: command palette · `+` or `Ctrl+Shift+T`: new tab · `∨`: profiles menu · double-click the tab row: maximize
- `Ctrl+,`: Settings (Startup, Interaction, Appearance, Color schemes, Rendering, Actions, profiles, settings.json). Changes are drafts until you **Save** (`Ctrl+S`) or **Discard** them.

- Panes: `Alt+Shift+=` split right, `Alt+Shift+-` split down, `Alt+Arrow` move focus, `Ctrl+Shift+W` close the pane; drag the divider to resize. On a phone, panes stack.
- Right-click: copy command / output, rerun, copy, paste, select all, split, clear. Pasting several lines, more than 5 KiB, or risky commands (recursive deletes, `curl … | sh`, invisible characters) opens a warning with the flagged lines. The demo clipboard starts with such a snippet.
- Setup: shown on first launch (Welcome, Your shell, Make it yours, Set up). Choices apply: theme, font size, plugins, imported PowerShell history. Run it again from the palette, Settings › Startup, or `#setup`.

Settings that act on the mock-up: theme, status bar, animations, tab width, font face and size, cursor shape, autosuggestions, syntax highlighting, copy on select, warn when closing several tabs, profile names and hiding profiles from the dropdown.

**In the desktop app, `claude` is the real Claude Code**: it runs in the pane's real zsh like any program (the tab takes the Claude icon and title while it runs), with your login, projects, permissions and slash commands. The installer can install it (Anthropic's Windows installer, `claude.exe` in `%USERPROFILE%\.local\bin`, which termindows puts on the shell's PATH; without Git for Windows, Claude Code's Bash tool uses MSYS2's bash). What follows is the web demo only, where there is no shell: a scripted Claude Code session from the mock-up.

Claude Code (web demo): the third tab opens with `claude` already running on a permission prompt (keys `1` `2` `3`, arrows, Esc). Type `claude` in any zsh tab, or pick it from the `∨` menu. Try "explain this project", "run the tests", `/` for commands, `!` for a zsh command, Shift+Tab for accept-edits and plan mode, Esc to interrupt, `/exit` to return to zsh. Edits it makes show up in `git status`.

Simulated commands: `ls`, `cd`, `cat`, `tree`, `mkdir`, `touch`, `rm`, `git status|log|branch|add|commit|push`, `fastfetch`, `history`, `which`, `theme`, `claude`, `explorer.exe`, `code`, `winget search`, `cargo build`…
