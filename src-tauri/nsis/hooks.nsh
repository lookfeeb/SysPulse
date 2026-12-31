; Keep the previous installation directory and upgrade record via installer.nsi.
; The standard Tauri check handles Sysora. Never kill unrelated helper processes.
!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\SysPulse.exe"
    !insertmacro CheckIfAppIsRunning "SysPulse.exe" "SysPulse"
  ${EndIf}
!macroend

!macro SysoraShortcut folder
  !insertmacro IsShortcutTarget "${folder}\SysPulse.lnk" "$INSTDIR\SysPulse.exe"
  Pop $0
  ${If} $0 = 1
    ${IfNot} ${FileExists} "${folder}\Sysora.lnk"
      CreateShortcut "${folder}\Sysora.lnk" "$INSTDIR\Sysora.exe"
      !insertmacro SetLnkAppUserModelId "${folder}\Sysora.lnk"
    ${EndIf}
    !insertmacro IsShortcutTarget "${folder}\Sysora.lnk" "$INSTDIR\Sysora.exe"
    Pop $0
    ${If} $0 = 1
      Delete "${folder}\SysPulse.lnk"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro SysoraShortcut "$SMPROGRAMS"
  !insertmacro SysoraShortcut "$DESKTOP"
!macroend
