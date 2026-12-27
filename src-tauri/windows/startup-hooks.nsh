!include "${__FILEDIR__}\startup-cleanup.nsh"

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro RemoveNexLoadMachineStartup
!macroend
