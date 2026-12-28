; Tauri's NSIS hooks (tauri.windows-release.conf.json's `installerHooks`).

; The app writes this value on every launch so its server starts at sign-in
; (launchd.rs `start_at_login`). Left behind, Windows would try to start a
; binary the uninstall just removed.
!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Dray"
!macroend

; An update starts while the last app is still closing, and Windows may be
; checking its file for a moment too. Tauri's template asks once who has it open
; and aborts on one it cannot close, with Dray closed and not updated
; (tauri-apps/tauri#16809). So wait for them, 20 seconds at most.
Var InUse
Var InUseSession
Var InUseTries
!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode = 1
    StrCpy $InUseTries 0
    ${Do}
      StrCpy $InUse 0
      !insertmacro RestartManager_StartSession $InUseSession
      ${If} $InUseSession != ""
        !insertmacro RestartManager_RegisterFile $InUseSession "$INSTDIR\${MAINBINARYNAME}.exe"
        ${If} $0 = 0
          System::Call 'RSTRTMGR::RmGetList(p $InUseSession, *i .r1, *i .r2, p 0, *i .r3) i .r0'
          ; ERROR_MORE_DATA: somebody has it.
          ${If} $0 = 234
            StrCpy $InUse 1
          ${EndIf}
        ${EndIf}
        !insertmacro RestartManager_EndSession $InUseSession
      ${EndIf}
      IntOp $InUseTries $InUseTries + 1
      ${If} $InUse = 0
      ${OrIf} $InUseTries >= 80
        ${ExitDo}
      ${EndIf}
      Sleep 250
    ${Loop}
  ${EndIf}
!macroend
