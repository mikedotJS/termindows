# termindows

Interactive mock-up of a **zsh terminal for Windows**: a Windows 11 / Windows Terminal window, Catppuccin Mocha (dark) and Latte (light) themes, Warp-style command blocks, a rounded powerline prompt, autosuggestions, syntax highlighting, Tab completion, a command palette, a Settings page, a scripted Claude Code session, split panes, a right-click menu with paste safety, and a first-launch setup wizard.

Grid: every size is a multiple of 4px. Shell rows are 20px (Cascadia Code 14/20) and the chrome uses 12/16. Tab row 40px, tabs 32px, caption buttons 46px, status bar 24px, taskbar 48px. Settings cards follow the WinUI SettingsCard defaults (min height 68px, padding 16px, 20px icon with a 20px gap, 4px between cards).

## Built in Rust

The app is written in Rust and compiled to WebAssembly. The page only carries the stylesheet; the window skeleton, the shell, tabs and panes, Claude Code, settings, the paste guard, the setup wizard and every timer-driven motion live in `crates/ui`.

```
crates/ui      termindows-ui: the app (wasm-bindgen + web-sys), one module per feature
crates/serve   termindows-serve: tiny std-only static file server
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

### Pixel and motion parity

`tests/pixel.js` plays the same scenarios on `reference/index.html` and on the Rust build, under a frozen clock (`page.clock`) and a seeded `Math.random`, and compares every capture pixel by pixel: the opening window, the Claude Code flow tick by tick (spinner every 120 ms, permission prompts, background pane), zsh editing, every Settings page, the palette, menus and panes, the paste guard (lines sent 350 ms apart), the setup wizard's install steps, CSS transitions frozen mid-flight, light theme and phone width. It also compares the timer schedule (every `setTimeout`/`setInterval`, its delay and the random draw it follows) and the scroll/focus state after each step.

```sh
cargo run -p termindows-serve --release -- . 8765 &   # serves reference/ and dist/
node tests/pixel.js                                    # PROBE=1 / TRACE=1 for state and timer traces
```

Current result: 217/217 frames identical across 11 scenarios, with identical timer schedules.

Chromium's rasterizer sometimes leaves 1-2 level anti-aliasing differences on curved edges when the machine is busy; the same signature appears when the reference is compared with itself (`SELF=1`) or the Rust build with itself (`RR=1`). A scenario that fails is therefore replayed once from scratch, and only a difference that comes back counts (`NORETRY=1` disables this).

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
