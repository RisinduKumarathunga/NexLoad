!ifndef NEXLOAD_STARTUP_CLEANUP
!define NEXLOAD_STARTUP_CLEANUP

!macro RemoveNexLoadMachineStartup
  ; Preserve the user's startup choice during an upgrade. Tauri's NSIS
  ; uninstaller removes the current-user Run value on a full uninstall.
  ${If} $UpdateMode <> 1
    Push $0
    ReadRegStr $0 HKLM "Software\Microsoft\Windows\CurrentVersion\Run" "NexLoad"
    ; The plugin can use HKLM when the app was run elevated.
    ${If} $0 == '$\"$INSTDIR\${MAINBINARYNAME}.exe$\" --autostart'
      DeleteRegValue HKLM "Software\Microsoft\Windows\CurrentVersion\Run" "NexLoad"
    ${EndIf}
    Pop $0
  ${EndIf}
!macroend

!endif
