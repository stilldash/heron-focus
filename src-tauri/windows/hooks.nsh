; Heron Focus installer hooks (bundle.windows.nsis.installerHooks).
;
; The site blocking helper is a SYSTEM scheduled task, so it needs admin once.
; The app registers it itself (`--install-helper`, one UAC dialog) and exits
; at once without a dialog when the current helper is already installed, so
; updates stay silent. Declining doesn't fail the install: Settings offers
; "Allow..." later. The return code is ignored on purpose.

!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --install-helper'
!macroend

; A real uninstall removes the helper and any Heron block from hosts (one UAC
; dialog, only if the helper is installed). Updates keep it.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-helper'
  ${EndIf}
!macroend
