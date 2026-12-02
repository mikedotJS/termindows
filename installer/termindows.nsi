; Termindows installer (NSIS 3). Build: ./build-desktop.sh windows, or
;   makensis -DAPPDIR=<folder with termindows.exe [+ WebView2Loader.dll]> -DOUTFILE=<setup.exe> installer/termindows.nsi
; Installs the app in Program Files with Start menu (and optional desktop) shortcuts and an entry
; in Settings > Apps; makes sure WebView2 is there; installs MSYS2 and zsh in C:\msys64 when zsh
; is missing (the shell termindows runs), and Claude Code (the Claude tab) when it is missing.
; Silent install: /S (the app's auto-update runs
; `/S /RUN`: install over the running version, then start the app). Silent uninstall: uninstall.exe /S.

Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef APPDIR
  !error "pass -DAPPDIR=<folder holding termindows.exe>"
!endif
!ifndef OUTFILE
  !define OUTFILE "termindows-setup.exe"
!endif

!define APP "Termindows"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Termindows"
!define MSYS "C:\msys64"
; Evergreen WebView2 runtime (client GUID) and its bootstrapper.
!define WV2_GUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define WV2_URL "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
!define MSYS2_URL "https://repo.msys2.org/distrib/msys2-x86_64-latest.exe"

Name "${APP}"
OutFile "${OUTFILE}"
InstallDir "$PROGRAMFILES64\${APP}"
InstallDirRegKey HKLM "Software\${APP}" "InstallDir"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
BrandingText "${APP} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "${APP}"

!define MUI_ICON "..\crates\desktop\icons\termindows.ico"
!define MUI_UNICON "..\crates\desktop\icons\termindows.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchApp
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${APP}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function LaunchApp
  ; Not elevated: the installer runs as administrator, the app should not.
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\termindows.exe"'
FunctionEnd

; Downloads $0 (url) to $1 (file) with PowerShell; $0 = 0 on success.
Function Download
  DetailPrint "Downloading $0"
  nsExec::ExecToLog `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$ProgressPreference='SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol='Tls12'; Invoke-WebRequest -UseBasicParsing -Uri '$0' -OutFile '$1'"`
  Pop $0
FunctionEnd

Section "${APP}" SecApp
  SectionIn RO
  SetShellVarContext all
  SetOutPath "$INSTDIR"
  ; An update starts while the app is closing: give it a moment, then make sure it is gone.
  Sleep 1000
  nsExec::Exec 'taskkill /F /IM termindows.exe'
  Pop $0
  SetOverwrite try
  File "${APPDIR}\termindows.exe"
  SetOverwrite on
  File /nonfatal "${APPDIR}\WebView2Loader.dll"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\termindows.exe" "" "$INSTDIR\termindows.exe" 0

  WriteRegStr HKLM "Software\${APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKLM "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNINST_KEY}" "Publisher" "${APP}"
  WriteRegStr HKLM "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\termindows.exe,0"
  WriteRegStr HKLM "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoRepair" 1
  WriteRegDWORD HKLM "${UNINST_KEY}" "EstimatedSize" 12000

  ; WebView2 ships with Windows 11 and current Windows 10; install it if it is missing.
  ReadRegStr $2 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WV2_GUID}" "pv"
  ${If} $2 == ""
    ReadRegStr $2 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WV2_GUID}" "pv"
  ${EndIf}
  ${If} $2 == ""
  ${OrIf} $2 == "0.0.0.0"
    StrCpy $0 "${WV2_URL}"
    StrCpy $1 "$TEMP\MicrosoftEdgeWebview2Setup.exe"
    Call Download
    ${If} $0 == 0
      DetailPrint "Installing the WebView2 runtime"
      nsExec::ExecToLog '"$1" /silent /install'
      Pop $0
    ${Else}
      DetailPrint "Could not download WebView2 ($0)"
    ${EndIf}
  ${Else}
    DetailPrint "WebView2 $2 already installed"
  ${EndIf}
SectionEnd

Section "Desktop shortcut" SecDesktop
  SetShellVarContext all
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\termindows.exe" "" "$INSTDIR\termindows.exe" 0
SectionEnd

Section "zsh (MSYS2)" SecZsh
  ${If} ${FileExists} "${MSYS}\usr\bin\zsh.exe"
    DetailPrint "zsh is already installed (${MSYS})"
    Return
  ${EndIf}
  ${IfNot} ${FileExists} "${MSYS}\usr\bin\bash.exe"
    StrCpy $0 "${MSYS2_URL}"
    StrCpy $1 "$TEMP\msys2-x86_64-latest.exe"
    Call Download
    ${If} $0 != 0
      MessageBox MB_ICONEXCLAMATION|MB_OK "Could not download MSYS2. Install it from https://www.msys2.org, then run: pacman -S zsh" /SD IDOK
      Return
    ${EndIf}
    DetailPrint "Installing MSYS2 in ${MSYS} (a few minutes)"
    nsExec::ExecToLog '"$1" in --confirm-command --accept-messages --root C:/msys64'
    Pop $0
    Delete "$1"
  ${EndIf}
  ; First start (keys, home), then the package update (twice: the first one may only update the
  ; core and stop), then zsh.
  DetailPrint "Updating MSYS2 and installing zsh"
  nsExec::ExecToLog '"${MSYS}\usr\bin\bash.exe" -lc "true"'
  Pop $0
  nsExec::ExecToLog '"${MSYS}\usr\bin\bash.exe" -lc "pacman --noconfirm -Syuu"'
  Pop $0
  nsExec::ExecToLog '"${MSYS}\usr\bin\bash.exe" -lc "pacman --noconfirm -Syuu"'
  Pop $0
  nsExec::ExecToLog '"${MSYS}\usr\bin\bash.exe" -lc "pacman --noconfirm -S --needed zsh git"'
  Pop $0
  ${If} ${FileExists} "${MSYS}\usr\bin\zsh.exe"
    DetailPrint "zsh installed"
  ${Else}
    MessageBox MB_ICONEXCLAMATION|MB_OK "zsh could not be installed. Open MSYS2 and run: pacman -S zsh" /SD IDOK
  ${EndIf}
SectionEnd

Section "Claude Code" SecClaude
  ; Anthropic's native installer for Windows, for the user running this setup: claude.exe in
  ; %USERPROFILE%\.local\bin, which termindows puts on the shell's PATH.
  ${If} ${FileExists} "$PROFILE\.local\bin\claude.exe"
    DetailPrint "Claude Code is already installed"
    Return
  ${EndIf}
  DetailPrint "Installing Claude Code"
  ; Anthropic's script, saved to a file and run by the 64-bit PowerShell (Sysnative: this
  ; installer is a 32-bit process, and the script refuses 32-bit PowerShell). Its output goes to
  ; %TEMP%\termindows-claude-install.log: a silent install shows nothing.
  StrCpy $0 "https://claude.ai/install.ps1"
  StrCpy $1 "$TEMP\claude-install.ps1"
  Call Download
  ${If} $0 == 0
    ; A PSModulePath inherited from PowerShell 7 (setup started from pwsh) points Windows
    ; PowerShell at modules it cannot load (Get-FileHash then "is not recognized"): let it use its own.
    System::Call 'Kernel32::SetEnvironmentVariable(t "PSModulePath", p 0)'
    nsExec::ExecToLog `"$SYSDIR\cmd.exe" /C ""$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$1" > "$TEMP\termindows-claude-install.log" 2>&1"`
    Pop $0
    Delete "$1"
  ${EndIf}
  ${If} ${FileExists} "$PROFILE\.local\bin\claude.exe"
    DetailPrint "Claude Code installed"
  ${Else}
    DetailPrint "Claude Code could not be installed ($0): see https://code.claude.com/docs"
  ${EndIf}
SectionEnd

LangString DESC_App ${LANG_ENGLISH} "The Termindows app, its Start menu shortcut and its uninstaller."
LangString DESC_Desktop ${LANG_ENGLISH} "A Termindows shortcut on the desktop."
LangString DESC_Claude ${LANG_ENGLISH} "Claude Code, Anthropic's coding agent, for the Claude tab (runs the real claude command). Skipped if it is already installed."
LangString DESC_Zsh ${LANG_ENGLISH} "MSYS2 and zsh in C:\msys64, the shell Termindows runs (downloads ~100 MB). Skipped if zsh is already there."
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} $(DESC_App)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_Desktop)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecZsh} $(DESC_Zsh)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecClaude} $(DESC_Claude)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInstSuccess
  ; /RUN: started by the app's auto-update, start the new version once installed.
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/RUN" $0
  ${IfNot} ${Errors}
    Exec '"$WINDIR\explorer.exe" "$INSTDIR\termindows.exe"'
  ${EndIf}
FunctionEnd

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP|MB_OK "Termindows needs 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  ; A silent install over an existing one (an update) keeps the user's choice of shortcuts.
  SetShellVarContext all
  ${If} ${Silent}
  ${AndIf} ${FileExists} "$PROGRAMFILES64\${APP}\termindows.exe"
    ; An update installs the app only: nothing the user left out at install time.
    SectionSetFlags ${SecClaude} 0
    ${IfNot} ${FileExists} "$DESKTOP\${APP}.lnk"
      SectionSetFlags ${SecDesktop} 0
    ${EndIf}
  ${EndIf}
  ${If} ${FileExists} "$PROFILE\.local\bin\claude.exe"
    SectionSetText ${SecClaude} "Claude Code (already installed)"
    SectionSetFlags ${SecClaude} 0
  ${EndIf}
  ${If} ${FileExists} "${MSYS}\usr\bin\zsh.exe"
    SectionSetText ${SecZsh} "zsh (already installed)"
    SectionSetFlags ${SecZsh} 0
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
FunctionEnd

Section "Uninstall"
  SetShellVarContext all
  ; Close a running copy first so its files can go.
  nsExec::Exec 'taskkill /F /IM termindows.exe'
  Pop $0
  Delete "$INSTDIR\termindows.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKLM "${UNINST_KEY}"
  DeleteRegKey HKLM "Software\${APP}"
  ; MSYS2 and zsh stay: other tools may use them (Settings > Apps lists MSYS2 separately).
SectionEnd
