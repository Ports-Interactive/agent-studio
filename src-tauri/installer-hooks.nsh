; What Agent Studio adds to Tauri's installer for Windows (bundle.windows.nsis.installerHooks).

; The app starts the installer of its update as the last thing it does, and Windows lets go of the program's file
; only once all of the app is gone. On a computer full of work that took ten seconds (2026-12-30), where Tauri's
; installer allows half a one and then stops at "Error opening file for writing". So an update waits until the
; file can be written, three times as long at most. If the app runs then, its user has opened it again: Tauri's
; installer would end it without a word, whatever it does by now, and allow that half second again. So this asks
; first, ends it itself and waits anew. Whoever says no has nothing installed, and the app offers the update again. Its
; words are Tauri's own.

; Waits until the program's file can be written, for half a minute: $R8 is more than 300 if it cannot by then.
!macro WaitForProgram
  ${For} $R8 1 300
    ${IfNot} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      ${Break}
    ${EndIf}
    ClearErrors
    FileOpen $R9 "$INSTDIR\${MAINBINARYNAME}.exe" a
    ${IfNot} ${Errors}
      FileClose $R9
      ${Break}
    ${EndIf}
    Sleep 100
  ${Next}
!macroend

; Has the plugin find or kill the program, as Tauri's own CheckIfAppIsRunning does: $R9 is 0 if it did.
!macro OfProgram DOES
  !if "${INSTALLMODE}" == "currentUser"
    nsis_tauri_utils::${DOES}ProcessCurrentUser "${MAINBINARYNAME}.exe"
  !else
    nsis_tauri_utils::${DOES}Process "${MAINBINARYNAME}.exe"
  !endif
  Pop $R9
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode = 1
    Push $R7
    Push $R8
    Push $R9
    ; Whether its user was asked already.
    StrCpy $R7 0
    ${Do}
      !insertmacro WaitForProgram
      ${If} $R8 <= 300
        ${ExitDo}
      ${EndIf}
      !insertmacro OfProgram Find
      ${If} $R9 = 0
      ${AndIf} $R7 = 0
        StrCpy $R7 1
        nsis_tauri_utils::StrReplace "$(appRunningOkKill)" "{{product_name}}" "${PRODUCTNAME}"
        Pop $R9
        ${If} ${Cmd} `MessageBox MB_OKCANCEL|MB_SETFOREGROUND "$R9" IDCANCEL`
          SetErrorLevel 1
          Quit
        ${EndIf}
      ${Else}
        nsis_tauri_utils::StrReplace "$(failedToKillApp)" "{{product_name}}" "${PRODUCTNAME}"
        Pop $R9
        ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_SETFOREGROUND "$R9" IDCANCEL`
          SetErrorLevel 1
          Quit
        ${EndIf}
      ${EndIf}
      !insertmacro OfProgram Kill
    ${Loop}
    ClearErrors
    Pop $R9
    Pop $R8
    Pop $R7
  ${EndIf}
!macroend
