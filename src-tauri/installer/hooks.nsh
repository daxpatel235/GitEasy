; Installer hooks for GitEasy.
;
; Tauri's NSIS template already creates the Start Menu entry, the uninstaller
; and the Add/Remove Programs registration. These hooks add:
;
;  * a desktop shortcut, created on install and removed on uninstall, the same
;    way the VS Code setup does it;
;  * an "Auto commit messages" page, shown after the files are installed and
;    before Finish. The models are NOT inside the installer: the page offers
;    both - GitEasy Commit 1.5B (843 MB, most accurate) and 0.5B (305 MB,
;    fastest) - each with a tick box and a line on what it is for, downloads
;    the ticked ones with a progress bar, checks them, and offers Retry - or
;    leaves them for GitEasy to download when Generate is first clicked;
;  * on uninstall, an offer to delete the downloaded models.
;
; The download is done by the installed GitEasy.exe itself
; (`GitEasy.exe --download-model <status file> <model id>...`), so the setup
; and the app use one downloader: the same folders, the same SHA-256 check,
; the same resume.
; The page and the download talk through three small files:
;
;   setup-status         written by GitEasy: percent, a sentence, the state
;   setup-status.alive   touched by this page twice a second; if the setup is
;                        closed, the download notices and stops
;   setup-status.cancel  created by "Download later"
;
; This file is included before Tauri declares its pages, so the page itself is
; declared from NSIS_HOOK_PREFINISHPAGE. That is not one of Tauri's own hooks:
; installer/installer.nsi (GitEasy's copy of Tauri's template) expands it right
; before the Finish page. Without that template the page is never shown. Functions that use ${MAINBINARYNAME} live inside that macro too,
; because the name is only defined after this file is included.
;
; Every string shown to people is plain ASCII: NSIS may read this file in the
; system code page.
;
; The model folder is under the user's %APPDATA%, read from the environment
; rather than $APPDATA: in a per-machine install the template switches $APPDATA
; to ProgramData, but GitEasy itself always uses the user's own folder.

!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "TextFunc.nsh"
!include "WinMessages.nsh"

!ifndef PBM_SETRANGE32
  !define PBM_SETRANGE32 0x0406
!endif
!ifndef PBM_SETPOS
  !define PBM_SETPOS 0x0402
!endif

; Must match MODELS in src-tauri/src/local_ai/install.rs.
!define GITEASY_MODEL_LARGE "GitEasy-Commit-1.5B-Q4_K_M.gguf"
!define GITEASY_MODEL_SMALL "GitEasy-Commit-0.5B-Q4_K_M.gguf"

Var GE_Dir      ; %APPDATA%\GitEasy\local-ai
Var GE_State    ; choose | running | finished
Var GE_Waited   ; polls without a status file, to notice a download that never started
Var GE_Models   ; the ids ticked, space separated: "1.5b 0.5b"
Var GE_Check    ; GitEasy Commit 1.5B
Var GE_Check2   ; GitEasy Commit 0.5B
Var GE_Desc     ; what each one is for, in grey under its tick box
Var GE_Desc2
Var GE_Intro
Var GE_Note
Var GE_Bar
Var GE_Status
Var GE_Retry
Var GE_Later
Var GE_Pct
Var GE_Text
Var GE_Phase

!macro NSIS_HOOK_POSTINSTALL
  ; A desktop icon, pointing at the installed executable.
  CreateShortcut "$DESKTOP\GitEasy.lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "" "$INSTDIR\${MAINBINARYNAME}.exe" 0
!macroend

!macro NSIS_HOOK_PREFINISHPAGE
  Page custom GitEasyModelPage GitEasyModelPageLeave

  ; --- The page ---------------------------------------------------------------

  Function GitEasyModelPage
    ; Updates and unattended installs never stop to ask.
    ${If} $PassiveMode = 1
    ${OrIf} $UpdateMode = 1
      Abort
    ${EndIf}

    ReadEnvStr $GE_Dir APPDATA
    StrCpy $GE_Dir "$GE_Dir\GitEasy\local-ai"

    ; Both already downloaded (a reinstall, or a repair): nothing to offer.
    ${If} ${FileExists} "$GE_Dir\model\${GITEASY_MODEL_LARGE}"
    ${AndIf} ${FileExists} "$GE_Dir\model\${GITEASY_MODEL_SMALL}"
      Abort
    ${EndIf}

    StrCpy $GE_State "choose"
    StrCpy $GE_Waited 0

    !insertmacro MUI_HEADER_TEXT "Auto commit messages" "Optional: a small AI model that writes a line for every file you commit."

    nsDialogs::Create 1018
    Pop $0
    ${If} $0 == error
      Abort
    ${EndIf}

    ${NSD_CreateLabel} 0 0 100% 22u "GitEasy can describe each file in a commit for you. The model runs on your computer's CPU: it works offline, and your code never leaves this computer. Pick one or both:"
    Pop $GE_Intro

    ; --- GitEasy Commit 1.5B ---
    ${NSD_CreateCheckbox} 0 28u 100% 11u "GitEasy Commit 1.5B  (843 MB)"
    Pop $GE_Check
    ${NSD_CreateLabel} 12u 40u -12u 10u "Most accurate. Best for bigger or more complex changes. About 1.5 s a file."
    Pop $GE_Desc
    SetCtlColors $GE_Desc 0x6B7280 transparent

    ; --- GitEasy Commit 0.5B ---
    ${NSD_CreateCheckbox} 0 55u 100% 11u "GitEasy Commit 0.5B  (305 MB)"
    Pop $GE_Check2
    ${NSD_CreateLabel} 12u 67u -12u 10u "Fastest and smallest. Great for everyday changes and older PCs. About 0.7 s a file."
    Pop $GE_Desc2
    SetCtlColors $GE_Desc2 0x6B7280 transparent

    ; The more accurate one is ticked by default - unless the person chose
    ; "Don't ask again" before, who is not opted back in.
    StrCpy $1 ""
    ClearErrors
    FileOpen $2 "$GE_Dir\choice" r
    ${IfNot} ${Errors}
      FileRead $2 $1
      FileClose $2
    ${EndIf}
    ${TrimNewLines} $1 $1
    ${If} $1 == "no"
      ${NSD_Uncheck} $GE_Check
    ${Else}
      ${NSD_Check} $GE_Check
    ${EndIf}
    ${NSD_Uncheck} $GE_Check2

    ; One already downloaded is shown as such, and cannot be ticked.
    ${If} ${FileExists} "$GE_Dir\model\${GITEASY_MODEL_LARGE}"
      ${NSD_SetText} $GE_Check "GitEasy Commit 1.5B  (already downloaded)"
      ${NSD_Uncheck} $GE_Check
      EnableWindow $GE_Check 0
    ${EndIf}
    ${If} ${FileExists} "$GE_Dir\model\${GITEASY_MODEL_SMALL}"
      ${NSD_SetText} $GE_Check2 "GitEasy Commit 0.5B  (already downloaded)"
      ${NSD_Uncheck} $GE_Check2
      EnableWindow $GE_Check2 0
    ${EndIf}

    ${NSD_CreateLabel} 0 84u 100% 22u "Skip this, and GitEasy offers them when you first click Generate. Add, switch or remove models any time in GitEasy's Settings, under Commit messages."
    Pop $GE_Note

    ; Shown once the download starts.
    ${NSD_CreateProgressBar} 0 28u 100% 12u ""
    Pop $GE_Bar
    ShowWindow $GE_Bar ${SW_HIDE}

    ${NSD_CreateLabel} 0 46u 100% 34u ""
    Pop $GE_Status
    ShowWindow $GE_Status ${SW_HIDE}

    ${NSD_CreateButton} 0 92u 64u 15u "Retry"
    Pop $GE_Retry
    ${NSD_OnClick} $GE_Retry GitEasyModelRetry
    ShowWindow $GE_Retry ${SW_HIDE}

    ${NSD_CreateButton} 0 92u 84u 15u "Download later"
    Pop $GE_Later
    ${NSD_OnClick} $GE_Later GitEasyModelLater
    ShowWindow $GE_Later ${SW_HIDE}

    nsDialogs::Show
  FunctionEnd

  Function GitEasyModelPageLeave
    ${If} $GE_State == "choose"
      ; The ticked models, by the ids install.rs knows them by.
      StrCpy $GE_Models ""
      ${NSD_GetState} $GE_Check $0
      ${If} $0 == ${BST_CHECKED}
        StrCpy $GE_Models "1.5b"
      ${EndIf}
      ${NSD_GetState} $GE_Check2 $0
      ${If} $0 == ${BST_CHECKED}
        StrCpy $GE_Models "$GE_Models 0.5b"
      ${EndIf}

      ${If} $GE_Models != ""
        Call GitEasyModelStart
        ; Stay on this page while it downloads.
        Abort
      ${EndIf}
    ${ElseIf} $GE_State == "running"
      Abort
    ${EndIf}
  FunctionEnd

  ; --- Downloading ------------------------------------------------------------

  Function GitEasyModelStart
    StrCpy $GE_State "running"
    StrCpy $GE_Waited 0

    ShowWindow $GE_Check ${SW_HIDE}
    ShowWindow $GE_Check2 ${SW_HIDE}
    ShowWindow $GE_Desc ${SW_HIDE}
    ShowWindow $GE_Desc2 ${SW_HIDE}
    ShowWindow $GE_Note ${SW_HIDE}
    ShowWindow $GE_Retry ${SW_HIDE}
    ${NSD_SetText} $GE_Intro "Downloading the ticked models. The bar is for everything together; each file is checked against its SHA-256 before GitEasy will use it."
    ShowWindow $GE_Bar ${SW_SHOW}
    ShowWindow $GE_Status ${SW_SHOW}
    ShowWindow $GE_Later ${SW_SHOW}

    SendMessage $GE_Bar ${PBM_SETRANGE32} 0 100
    SendMessage $GE_Bar ${PBM_SETPOS} 0 0
    ${NSD_SetText} $GE_Status "Starting the download..."

    ; Next and Back wait until it has finished, failed or been put off.
    GetDlgItem $0 $HWNDPARENT 1
    EnableWindow $0 0
    GetDlgItem $0 $HWNDPARENT 3
    EnableWindow $0 0

    CreateDirectory "$GE_Dir"
    Delete "$GE_Dir\setup-status"
    Delete "$GE_Dir\setup-status.cancel"
    Call GitEasyModelHeartbeat

    ; As the signed-in user, not elevated: the files belong in their folder.
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" '--download-model "$GE_Dir\setup-status" $GE_Models'

    ${NSD_CreateTimer} GitEasyModelPoll 500
  FunctionEnd

  Function GitEasyModelHeartbeat
    FileOpen $9 "$GE_Dir\setup-status.alive" w
    FileWrite $9 "alive"
    FileClose $9
  FunctionEnd

  Function GitEasyModelPoll
    Call GitEasyModelHeartbeat

    ${IfNot} ${FileExists} "$GE_Dir\setup-status"
      IntOp $GE_Waited $GE_Waited + 1
      ; Twenty seconds with no word from the download: it never started.
      ${If} $GE_Waited > 40
        StrCpy $GE_Text "The download could not be started."
        Call GitEasyModelFailed
      ${EndIf}
      Return
    ${EndIf}

    ClearErrors
    FileOpen $9 "$GE_Dir\setup-status" r
    ${If} ${Errors}
      Return
    ${EndIf}
    FileRead $9 $GE_Pct
    FileRead $9 $GE_Text
    FileRead $9 $GE_Phase
    FileClose $9
    ${TrimNewLines} $GE_Pct $GE_Pct
    ${TrimNewLines} $GE_Text $GE_Text
    ${TrimNewLines} $GE_Phase $GE_Phase

    ; Caught mid-write: try again on the next tick.
    ${If} $GE_Phase == ""
      Return
    ${EndIf}

    SendMessage $GE_Bar ${PBM_SETPOS} $GE_Pct 0
    ${NSD_SetText} $GE_Status $GE_Text

    ${If} $GE_Phase == "done"
      ${NSD_KillTimer} GitEasyModelPoll
      StrCpy $GE_State "finished"
      SendMessage $GE_Bar ${PBM_SETPOS} 100 0
      ShowWindow $GE_Later ${SW_HIDE}
      GetDlgItem $0 $HWNDPARENT 1
      EnableWindow $0 1
    ${ElseIf} $GE_Phase == "error"
    ${OrIf} $GE_Phase == "cancelled"
      Call GitEasyModelFailed
    ${EndIf}
  FunctionEnd

  Function GitEasyModelFailed
    ${NSD_KillTimer} GitEasyModelPoll
    StrCpy $GE_State "finished"
    ShowWindow $GE_Later ${SW_HIDE}
    ShowWindow $GE_Retry ${SW_SHOW}
    ${NSD_SetText} $GE_Status "$GE_Text$\r$\nClick Retry, or Next to finish - GitEasy can download it when you first click Generate."
    GetDlgItem $0 $HWNDPARENT 1
    EnableWindow $0 1
  FunctionEnd

  Function GitEasyModelRetry
    Pop $0 ; the button
    Call GitEasyModelStart
  FunctionEnd

  Function GitEasyModelLater
    Pop $0 ; the button
    FileOpen $9 "$GE_Dir\setup-status.cancel" w
    FileWrite $9 "cancel"
    FileClose $9

    ${NSD_KillTimer} GitEasyModelPoll
    StrCpy $GE_State "finished"
    ShowWindow $GE_Later ${SW_HIDE}
    ${NSD_SetText} $GE_Status "Paused. GitEasy continues the download from where it stopped when you first click Generate."
    GetDlgItem $0 $HWNDPARENT 1
    EnableWindow $0 1
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Leaving a dead shortcut behind after an uninstall is the thing people
  ; notice, so it goes first - before the executable it points at is removed.
  Delete "$DESKTOP\GitEasy.lnk"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Push $R0
  ReadEnvStr $R0 APPDATA

  ; Never asked during an update or a silent uninstall, and never deleted
  ; unless the person says so.
  ${If} $UpdateMode = 1
  ${OrIf} ${Silent}
    Goto giteasy_ai_keep
  ${EndIf}
  IfFileExists "$R0\GitEasy\local-ai\model\*.*" 0 giteasy_ai_keep
  MessageBox MB_YESNO|MB_ICONQUESTION "Also delete the downloaded auto commit message models?$\r$\n$\r$\nKeep them if you plan to install GitEasy again, so they do not have to be downloaded again." /SD IDNO IDNO giteasy_ai_keep
  RMDir /r "$R0\GitEasy\local-ai\engine"
  RMDir /r "$R0\GitEasy\local-ai\model"
  RMDir /r "$R0\GitEasy\local-ai\downloads"

giteasy_ai_keep:
  Pop $R0
!macroend
