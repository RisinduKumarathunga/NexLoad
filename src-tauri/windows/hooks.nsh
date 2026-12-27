!include "${__FILEDIR__}\startup-cleanup.nsh"

!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\nexload-register.ps1" -Action Register' $0
  ${If} $0 != 0
    MessageBox MB_ICONEXCLAMATION "NexLoad could not register its browser host. Browser downloads will remain in the browser."
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro RemoveNexLoadMachineStartup
  ExecWait '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\nexload-register.ps1" -Action Unregister' $0
  ${If} $0 != 0
    MessageBox MB_ICONEXCLAMATION "NexLoad could not remove its browser registration."
  ${EndIf}
!macroend
