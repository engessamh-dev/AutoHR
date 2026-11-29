; CNSArch installer hooks (included by Tauri's NSIS template).
;
; Tauri's "Delete the application data" checkbox only removes %APPDATA%\com.autohr.app and
; %LOCALAPPDATA%\com.autohr.app (the WebView data). CNSArch keeps its own state in
; %APPDATA%\CNSArch: config.json (which data and backup folders to use), integrity.key and Logs.
; While config.json survives, a reinstall goes straight to the sign-in screen instead of the
; first-run setup. This hook finishes the job when the box is ticked.
;
; Employee data is never deleted here:
;  * The data and backup folders chosen during setup (for example D:\CNSArch-Data) are never
;    touched. They live outside %APPDATA%\CNSArch.
;  * Installs from before the folder choice keep the database itself in %APPDATA%\CNSArch.
;    If that folder holds anything besides config.json, integrity.key and Logs, the whole
;    folder is renamed to CNSArch-removed-YYYYMMDD-HHMMSS instead of being deleted, so it
;    can be recovered.
;  * Nothing runs on an update (/UPDATE) or when the box is not ticked.

!macro NSIS_HOOK_POSTUNINSTALL
  ; The Tauri CLI in use (2.12) sets the checkbox state only from the dialog. Accept
  ; /DELETEAPPDATA on the command line too, for silent uninstalls (support, and the CI test).
  ClearErrors
  ${GetOptions} $CMDLINE "/DELETEAPPDATA" $0
  ${IfNot} ${Errors}
    StrCpy $DeleteAppDataCheckboxState 1
  ${EndIf}
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    Push $R0
    Push $R1
    Push $R2
    StrCpy $R2 "$APPDATA\CNSArch"
    ${If} ${FileExists} "$R2\*.*"
      ; $R1 = 1 when the folder holds anything that is not the program's own state.
      StrCpy $R1 0
      ClearErrors
      FindFirst $R0 $0 "$R2\*.*"
      ${DoUntil} ${Errors}
        ${If} $0 != "."
        ${AndIf} $0 != ".."
        ${AndIf} $0 != "config.json"
        ${AndIf} $0 != "integrity.key"
        ${AndIf} $0 != "Logs"
          StrCpy $R1 1
        ${EndIf}
        ClearErrors
        FindNext $R0 $0
      ${Loop}
      FindClose $R0

      ${If} $R1 = 0
        DetailPrint "Removing CNSArch settings: $R2"
        RmDir /r "$R2"
      ${Else}
        ${GetTime} "" "L" $0 $1 $R0 $3 $4 $5 $6
        ; $R0=year $1=month $0=day $4=hour $5=minute $6=second
        StrCpy $R1 "$APPDATA\CNSArch-removed-$R0$1$0-$4$5$6"
        DetailPrint "Keeping CNSArch data, moved to: $R1"
        ClearErrors
        Rename "$R2" "$R1"
        ${If} ${Errors}
          ; Could not move it (a file is open). At least forget the folder choice so the next
          ; start offers setup; nothing is deleted.
          DetailPrint "Could not move $R2; removing config.json only"
          Delete "$R2\config.json"
        ${EndIf}
      ${EndIf}
    ${EndIf}
    Pop $R2
    Pop $R1
    Pop $R0
  ${EndIf}
!macroend
