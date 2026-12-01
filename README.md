# termindows

Interactive mock-up of a **zsh terminal for Windows**: a Windows 11 / Windows Terminal window, Catppuccin Mocha (dark) and Latte (light) themes, Warp-style command blocks, a rounded powerline prompt, autosuggestions, syntax highlighting, Tab completion, a command palette, a Settings page, a scripted Claude Code session, split panes, a right-click menu with paste safety, and a first-launch setup wizard.

Grid: every size is a multiple of 4px. Shell rows are 20px (Cascadia Code 14/20) and the chrome uses 12/16. Tab row 40px, tabs 32px, caption buttons 46px, status bar 24px, taskbar 48px. Settings cards follow the WinUI SettingsCard defaults (min height 68px, padding 16px, 20px icon with a 20px gap, 4px between cards).

Open `index.html` in a browser, then type `help`.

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
