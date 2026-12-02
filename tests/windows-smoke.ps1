# Launches termindows.exe, types command lines into the real shell and saves a screenshot after
# each step. Fails if the app exits or never shows its window.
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
}
function Focus-App { [void]$wsh.AppActivate($proc.Id); Start-Sleep -Milliseconds 300 }
# SendKeys treats + ^ % ~ ( ) { } [ ] as syntax.
function Esc-Keys([string]$s) { ($s.ToCharArray() | ForEach-Object { if ('+^%~(){}[]'.Contains($_)) { "{$_}" } else { "$_" } }) -join '' }
function Run([string]$line, [int]$ms = 1500) {
  Focus-App
  [System.Windows.Forms.SendKeys]::SendWait((Esc-Keys $line))
  [System.Windows.Forms.SendKeys]::SendWait("{ENTER}")
  Start-Sleep -Milliseconds $ms
}

$proc = Start-Process -FilePath $Exe -PassThru
Start-Sleep -Seconds 10
if ($proc.HasExited) { throw "termindows.exe exited with code $($proc.ExitCode)" }
$proc.Refresh()
if ($proc.MainWindowHandle -eq 0) { throw "termindows.exe has no window" }
Write-Host "window: $($proc.MainWindowTitle)"
Shot "01-start"
# The setup wizard shows on first run.
Focus-App; [System.Windows.Forms.SendKeys]::SendWait("{ESC}"); Start-Sleep -Milliseconds 800
Shot "02-ready"

$ws = ($env:GITHUB_WORKSPACE -replace '\\', '/') -replace '^([A-Za-z]):', { '/' + $_.Groups[1].Value.ToLower() }
Run "echo zsh `$ZSH_VERSION on `$(uname -s)"
Run "cd $ws"
Run "ls --color=always"
Run "git log --oneline -3"
Run "printf '\e[1;31mred\e[0m \e[38;5;208morange\e[0m \e[32mgreen\e[0m\n'; false"
Shot "03-commands"
Run "sleep 5" 1500
Focus-App; [System.Windows.Forms.SendKeys]::SendWait("^c"); Start-Sleep -Milliseconds 1500
Run "cd /c/Windows"
Run "pwd"
Focus-App; [System.Windows.Forms.SendKeys]::SendWait("notacomm"); Start-Sleep -Milliseconds 600
Shot "04-ctrl-c-cd"
Focus-App; [System.Windows.Forms.SendKeys]::SendWait("^l"); Start-Sleep -Milliseconds 400
Focus-App; [System.Windows.Forms.SendKeys]::SendWait("{BACKSPACE 8}"); Start-Sleep -Milliseconds 300
Run "claude" 2000
Shot "05-claude"

if ($proc.HasExited) { throw "termindows.exe exited during the run" }
Stop-Process -Id $proc.Id
Write-Host "ok"
