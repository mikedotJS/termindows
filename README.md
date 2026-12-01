# termindows

Interactive mock-up of a **zsh terminal for Windows**: a Windows 11 / Windows Terminal window, Catppuccin Mocha (dark) and Latte (light) themes, Warp-style command blocks, a rounded powerline prompt, autosuggestions, syntax highlighting, Tab completion, a command palette and a Settings page.

Grid: every size is a multiple of 4px. Shell rows are 20px (Cascadia Code 14/20) and the chrome uses 12/16. Tab row 40px, tabs 32px, caption buttons 46px, status bar 24px, taskbar 48px. Settings cards follow the WinUI SettingsCard defaults (min height 68px, padding 16px, 20px icon with a 20px gap, 4px between cards).

Open `index.html` in a browser, then type `help`.

- `Tab`: complete (menu when there are several matches) · `→`: accept the grey suggestion
- `↑` / `↓`: history · `Ctrl+L`: clear · `Ctrl+C`: cancel the line
- Theme: System / Light / Dark switcher in the status bar, in the palette, in Settings, or `theme light|dark|system` (remembered; "System" follows the OS setting)
- `Ctrl+Shift+P`: command palette · `+` or `Ctrl+Shift+T`: new tab · `∨`: profiles menu · double-click the tab row: maximize
- `Ctrl+,`: Settings (Startup, Interaction, Appearance, Color schemes, Rendering, Actions, profiles, settings.json). Changes are drafts until you **Save** (`Ctrl+S`) or **Discard** them.

Settings that act on the mock-up: theme, status bar, animations, tab width, font face and size, cursor shape, autosuggestions, syntax highlighting, copy on select, warn when closing several tabs, profile names and hiding profiles from the dropdown.

Simulated commands: `ls`, `cd`, `cat`, `tree`, `mkdir`, `touch`, `rm`, `git status|log|branch|add|commit|push`, `fastfetch`, `history`, `which`, `theme`, `explorer.exe`, `code`, `winget search`, `cargo build`…
