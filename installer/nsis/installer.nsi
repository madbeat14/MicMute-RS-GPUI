; MicMuteRs GPUI NSIS installer (NSIS 3, MUI2, per-user install).
;
; Built by installer/build-installers.ps1:
;
;   makensis /DVERSION=<x.y.z> /DEXE_PATH=<micmute-gpui.exe> ^
;            /DOUT_FILE=<...>-setup.exe /DICON=<assets\mic_white.ico> installer.nsi
;
; Per-user on purpose: no elevation, installs into
; %LOCALAPPDATA%\Programs\MicMuteRs GPUI and registers in HKCU only. The Tauri
; "MicMuteRs" package uses different paths/keys, so both can coexist.
;
; The scheduled task "MicMuteStartup" is shared with the Tauri build. The
; uninstaller only deletes it when it still launches this installation.

!ifndef VERSION
  !error "VERSION is not defined; build with installer\build-installers.ps1."
!endif
!ifndef EXE_PATH
  !error "EXE_PATH is not defined; build with installer\build-installers.ps1."
!endif
!ifndef OUT_FILE
  !error "OUT_FILE is not defined; build with installer\build-installers.ps1."
!endif
!ifndef ICON
  !error "ICON is not defined; build with installer\build-installers.ps1."
!endif

!define APP_NAME "MicMuteRs GPUI"
!define APP_EXE "micmute-gpui.exe"
!define PUBLISHER "madbeat14"
!define HOMEPAGE "https://github.com/madbeat14/MicMute-RS-GPUI"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"
!define APP_KEY "Software\madbeat14\MicMuteRs GPUI"

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user

Name "${APP_NAME} ${VERSION}"
BrandingText "${APP_NAME} ${VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${APP_KEY}" "InstallLocation"
ShowInstDetails show
ShowUninstDetails show

Icon "${ICON}"
UninstallIcon "${ICON}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}.0"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "FileDescription" "${APP_NAME} installer"
VIAddVersionKey "LegalCopyright" "MIT License"
VIAddVersionKey "Comments" "${HOMEPAGE}"

!include "MUI2.nsh"
!include "FileFunc.nsh"

!define MUI_ABORTWARNING
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Run ${APP_NAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"

; Delete the shared "MicMuteStartup" scheduled task only when its action still
; points at $INSTDIR\micmute-gpui.exe (case-insensitive, optional quotes).
; Every failure is ignored so a missing task can never fail an uninstall.
; $$ emits a literal $ to PowerShell; $INSTDIR is expanded by NSIS at runtime.
!macro RemoveSharedStartupTask
  DetailPrint "Checking the shared MicMuteStartup scheduled task..."
  nsExec::Exec `"powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$t=Get-ScheduledTask MicMuteStartup -EA 0; if (($$t.Actions.Execute -replace '\x22', '') -ieq '$INSTDIR\${APP_EXE}') { $$t | Unregister-ScheduledTask -Confirm:$$false }"`
  Pop $0
!macroend

Section "!${APP_NAME}" SecMain
  SectionIn RO
  SetShellVarContext current

  DetailPrint "Closing any running ${APP_NAME}..."
  nsExec::Exec 'taskkill /IM ${APP_EXE} /F'
  Pop $0
  Sleep 700

  SetOutPath "$INSTDIR"
  File "/oname=${APP_EXE}" "${EXE_PATH}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0

  ; Estimated size of the installed tree, in KB.
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2

  WriteRegStr HKCU "${APP_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "${HOMEPAGE}"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0

  DetailPrint "Installed ${APP_NAME} ${VERSION} to $INSTDIR"
SectionEnd

Section /o "Desktop shortcut" SecDesktop
  SetShellVarContext current
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "${APP_NAME} (required)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Create a shortcut on the desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  SetShellVarContext current

  DetailPrint "Closing any running ${APP_NAME}..."
  nsExec::Exec 'taskkill /IM ${APP_EXE} /F'
  Pop $0
  Sleep 700

  !insertmacro RemoveSharedStartupTask

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"

  ; %LOCALAPPDATA%\MicMute (user configuration) is intentionally left in place.
SectionEnd
