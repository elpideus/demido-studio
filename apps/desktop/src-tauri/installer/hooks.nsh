; What Demido's setup does besides Tauri's own steps on Windows (DECISIONS F53). Tauri looks only for the window's program;
; the server behind it goes on when the window is closed (F5), and Windows replaces and removes no file that runs.

!macro DEMIDO_STOP
  ${If} ${FileExists} "$INSTDIR\demido.exe"
    DetailPrint "Stopping Demido"
    ; Asked first, so that it puts its things away: it says when its process has ended.
    nsExec::Exec '"$INSTDIR\demido.exe" stop'
    Pop $0
    ; Then whatever of this folder still runs: one that hangs, WhatsApp's helper. No other Demido is touched.
    nsExec::Exec "powershell.exe -NoProfile -NonInteractive -Command $\"Get-Process demido, demido-whatsapp -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path.StartsWith('$INSTDIR\') } | ForEach-Object { Stop-Process -Id $$_.Id -Force; Wait-Process -Id $$_.Id -Timeout 10 }$\""
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro DEMIDO_STOP
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\demido.exe"
    nsExec::Exec '"$INSTDIR\demido.exe" start-with-computer off'
    Pop $0
  ${EndIf}
  !insertmacro DEMIDO_STOP
  ; The user the sandbox runs as, with its firewall rules. Only an administrator can take them away, so it is asked.
  ${If} $UpdateMode <> 1
  ${AndIf} $PassiveMode <> 1
  ${AndIfNot} ${Silent}
  ${AndIf} ${FileExists} "$LOCALAPPDATA\demido\data\sandbox\*.*"
    ReadEnvStr $0 ProgramData
    ${If} ${FileExists} "$0\Demido\sandbox\*.*"
      MessageBox MB_YESNO|MB_ICONQUESTION "Demido made a Windows user, DemidoSandbox, that the programs of a model run as. Remove it too? Windows asks for an administrator." IDNO demido_keeps_sandbox
      nsExec::Exec '"$INSTDIR\demido.exe" sandbox remove --yes'
      Pop $0
      demido_keeps_sandbox:
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ${If} $DeleteAppDataCheckboxState = 1
      ; "Delete the application data" was ticked: Demido's own folder is that, not only the window's.
      RMDir /r "$LOCALAPPDATA\demido\data"
      RMDir "$LOCALAPPDATA\demido"
    ${ElseIf} ${FileExists} "$LOCALAPPDATA\demido\data\*.*"
    ${AndIf} $PassiveMode <> 1
    ${AndIfNot} ${Silent}
      MessageBox MB_OK|MB_ICONINFORMATION "Your conversations, settings and models are still in $LOCALAPPDATA\demido\data. Delete that folder if you do not want them any more: models take up gigabytes."
    ${EndIf}
  ${EndIf}
!macroend
