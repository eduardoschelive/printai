; printaí's installer: per user, no admin rights. Built by installer/build.sh,
; which passes VERSION, EXE (the release build), ICON and OUT.

Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"

!ifndef VERSION
  !error "VERSION is missing: build with installer/build.sh"
!endif
!ifndef EXE
  !error "EXE is missing: build with installer/build.sh"
!endif
!ifndef ICON
  !error "ICON is missing: build with installer/build.sh"
!endif
!ifndef OUT
  !error "OUT is missing: build with installer/build.sh"
!endif

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\printai"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "printaí"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\printai"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "printaí ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "printaí"
VIAddVersionKey "FileDescription" "printaí installer"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Eduardo Guiraldelli Schelive, MIT License"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
; Ends by opening printaí on its Settings: a tray app that starts silently
; looks like nothing happened.
!define MUI_FINISHPAGE_RUN "$INSTDIR\printai.exe"
!define MUI_FINISHPAGE_RUN_PARAMETERS "--settings"
!define MUI_FINISHPAGE_RUN_TEXT "Open printaí"

!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; A running printaí holds its file: close it first.
!macro CLOSE_PRINTAI
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM printai.exe'
  Pop $0
  Sleep 500
!macroend

Section "printaí"
  !insertmacro CLOSE_PRINTAI
  SetOutPath "$INSTDIR"
  File "/oname=printai.exe" "${EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; The shortcuts open Settings too, also when printaí is already running.
  CreateShortCut "$SMPROGRAMS\printaí.lnk" "$INSTDIR\printai.exe" "--settings" "$INSTDIR\printai.exe" 0
  CreateShortCut "$DESKTOP\printaí.lnk" "$INSTDIR\printai.exe" "--settings" "$INSTDIR\printai.exe" 0

  ; Start with Windows, as the switch in Settings writes it.
  WriteRegStr HKCU "${RUN_KEY}" "printai" '"$INSTDIR\printai.exe"'

  ; Windows Settings > Apps.
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "printaí"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" '"$INSTDIR\printai.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$0"
SectionEnd

; Takes away what the installer put in place. Settings and screenshots stay.
Section "Uninstall"
  !insertmacro CLOSE_PRINTAI
  Delete "$INSTDIR\printai.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\printaí.lnk"
  Delete "$DESKTOP\printaí.lnk"
  DeleteRegValue HKCU "${RUN_KEY}" "printai"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
