# termindows

Interactive mock-up of a **zsh terminal for Windows**: a Windows 11 / Windows Terminal window, Catppuccin Mocha (dark) and Latte (light) themes, Warp-style command blocks, a rounded powerline prompt, autosuggestions, syntax highlighting, Tab completion, a command palette, a Settings page, a scripted Claude Code session, split panes, a right-click menu with paste safety, and a first-launch setup wizard.

Grid: every size is a multiple of 4px. Shell rows are 20px (Cascadia Code 14/20) and the chrome uses 12/16. Tab row 40px, tabs 32px, caption buttons 46px, status bar 24px, taskbar 48px. Settings cards follow the WinUI SettingsCard defaults (min height 68px, padding 16px, 20px icon with a 20px gap, 4px between cards).

## Built in Rust

The app is written in Rust and compiled to WebAssembly. The page only carries the stylesheet; the window skeleton, the shell, tabs and panes, Claude Code, settings, the paste guard, the setup wizard and every timer-driven motion live in `crates/ui`.

```
crates/ui      termindows-ui: the app (wasm-bindgen + web-sys), one module per feature
crates/serve   termindows-serve: tiny std-only static file server
crates/desktop termindows: the desktop app (native frameless window, system WebView, dist/ embedded)
web/           index.html (head + module loader) and style.css
reference/     the original HTML/JS mock-up, kept as the pixel reference
tests/pixel.js pixel + motion parity harness (Playwright)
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

The Windows zip holds `termindows.exe` and `WebView2Loader.dll` (keep them side by side). WebView2 ships with Windows 10/11; on an older system install the Evergreen WebView2 Runtime.

#### A real shell behind it

In the app, terminal tabs run a real shell instead of the simulation. The host (`crates/desktop/src/shell.rs`) picks `C:\msys64\usr\bin\zsh.exe`, then MSYS2 bash, then Git for Windows bash, then `cmd.exe` (on Linux/macOS: zsh, bash, `sh`); `TERMINDOWS_SHELL` overrides the choice. Each command line runs with `<shell> -c` in the tab's real folder; its output streams into the same command blocks, ANSI colours mapped onto the theme (16, 256 and 24-bit colours, bold, dim, italic, underline, `\r` progress lines). The prompt and status bar show the real folder, git branch, exit code and duration.

- `cd` is handled by the host, so every pane and tab keeps its own folder; new panes open where the focused one is.
- Tab completes command names from `PATH` and paths from the real file system; unknown commands are underlined as you type.
- Ctrl+C stops the running command's whole process tree (`taskkill /T` on Windows, the process group elsewhere).
- `claude`, `theme`, `clear`, `exit`, `help` and `history` stay termindows commands; `claude` is still the Claude Code mock-up.

Limits: there is no pseudo-terminal yet, so each line runs in a fresh non-interactive shell (no shell variables or aliases carried between lines, no stdin) and full-screen programs (`vim`, `less`, `htop`) do not work; ConPTY would be the next step. The real-shell path was tested in the Linux build under Xvfb with zsh 5.9; the Windows `.exe` is cross-compiled and has not been run on Windows yet.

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

Claude Code: the third tab opens with `claude` already running on a permission prompt (keys `1` `2` `3`, arrows, Esc). Type `claude` in any zsh tab, or pick it from the `∨` menu. Try "explain this project", "run the tests", `/` for commands, `!` for a zsh command, Shift+Tab for accept-edits and plan mode, Esc to interrupt, `/exit` to return to zsh. Edits it makes show up in `git status`.

Simulated commands: `ls`, `cd`, `cat`, `tree`, `mkdir`, `touch`, `rm`, `git status|log|branch|add|commit|push`, `fastfetch`, `history`, `which`, `theme`, `claude`, `explorer.exe`, `code`, `winget search`, `cargo build`…
