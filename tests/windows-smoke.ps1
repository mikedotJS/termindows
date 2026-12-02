# Launches termindows.exe (WebView2 + ConPTY + MSYS2 zsh), types into the real terminal and saves a
# screenshot after each group of steps. Fails if the app exits or never shows its window.
param([string]$Exe = "target/release/termindows.exe", [string]$Out = "shots")
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$wsh = New-Object -ComObject WScript.Shell

function Shot([string]$name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save((Join-Path $Out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
  Write-Host "shot $name"
}
function Focus-App { [void]$wsh.AppActivate($proc.Id); Start-Sleep -Milliseconds 300 }
# SendKeys treats + ^ % ~ ( ) { } [ ] as syntax.
function Esc-Keys([string]$s) { ($s.ToCharArray() | ForEach-Object { if ('+^%~(){}[]'.Contains($_)) { "{$_}" } else { "$_" } }) -join '' }
function Keys([string]$k, [int]$ms = 600) { Focus-App; [System.Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $ms }
function Run([string]$line, [int]$ms = 2500) { Keys (Esc-Keys $line) 100; Keys "{ENTER}" $ms }

$env:TERMINDOWS_SKIP_SETUP = "1"
$env:TERMINDOWS_PTY_LOG = (Join-Path (Resolve-Path $Out) "pty.log")
$proc = Start-Process -FilePath $Exe -PassThru
Start-Sleep -Seconds 12
if ($proc.HasExited) { throw "termindows.exe exited with code $($proc.ExitCode)" }
$proc.Refresh()
if ($proc.MainWindowHandle -eq 0) { throw "termindows.exe has no window" }
Write-Host "window: $($proc.MainWindowTitle)"
# The app icon: embedded in the exe (resource 1) and set on the window (small and taskbar).
[System.Drawing.Icon]::ExtractAssociatedIcon((Resolve-Path $Exe)).ToBitmap().Save((Join-Path $Out "00-exe-icon.png"), [System.Drawing.Imaging.ImageFormat]::Png)
Add-Type -Namespace W -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern System.IntPtr SendMessageW(System.IntPtr h, int m, System.IntPtr w, System.IntPtr l);'
$small = [W.U]::SendMessageW($proc.MainWindowHandle, 0x7F, [System.IntPtr]0, [System.IntPtr]0)
$big = [W.U]::SendMessageW($proc.MainWindowHandle, 0x7F, [System.IntPtr]1, [System.IntPtr]0)
if ($small -eq 0 -or $big -eq 0) { throw "window icon missing (small=$small big=$big)" }
[System.Drawing.Icon]::FromHandle($big).ToBitmap().Save((Join-Path $Out "00-window-icon.png"), [System.Drawing.Imaging.ImageFormat]::Png)
Write-Host "icons: exe resource and window (small=$small big=$big)"
Shot "01-start"

$ws = ($env:GITHUB_WORKSPACE -replace '\\', '/') -replace '^([A-Za-z]):', { '/' + $_.Groups[1].Value.ToLower() }
Run 'echo rc=$TW_RC_LOADED $ZSH_VERSION $(uname -o)'
Run 'greet windows'
Run 'export FOO=persisted'
Run 'echo FOO=$FOO'
Run "cd $ws && git log --oneline -2"
Run 'll | head -5'
Run 'git --version; where git'
Shot "02-zshrc-and-commands"
Run 'printf "\e[1;31mred\e[0m \e[38;5;208morange\e[0m \e[32mgreen\e[0m\n"; false'
Run 'sleep 30' 1500
Keys "^c" 2000
Run 'sleep 30' 1500
Keys "^z" 2000
Run 'jobs'
Run 'kill %1'
Run 'cd /c/Windows && pwd'
Shot "03-signals-jobs-cd"
Run 'cd ~ && vim -u NONE .zshrc' 3000
Shot "04-vim"
Keys ":q!{ENTER}" 2500
Run 'cmd.exe //c ver'
# The real Claude Code, where the installer put it (the Claude tab runs it).
$claude = Test-Path (Join-Path $env:USERPROFILE '.local\bin\claude.exe')
if ($claude) { Run 'claude --version' 6000 }
Run 'echo after vim'
Shot "05-after-vim"

if ($proc.HasExited) { throw "termindows.exe exited during the run" }
Stop-Process -Id $proc.Id
# What zsh printed: .zshrc loaded (its variable and function), cd chained with another command.
$log = Get-Content -Raw $env:TERMINDOWS_PTY_LOG
$wants = @('rc=yes', 'hello from .zshrc, windows', '/c/Windows')
if ($claude) { $wants += '(Claude Code)' }
foreach ($want in $wants) {
  if (-not $log.Contains($want)) { throw "not in the terminal output: $want" }
}
Write-Host "checked: .zshrc loaded, cd && pwd$(if ($claude) { ', claude --version' })"
Write-Host "ok"
