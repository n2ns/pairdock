; Tauri restores the previous path in .onInit. Adjust it before showing the
; directory page. A silent install has no GUI and takes the same path below.
!define MUI_CUSTOMFUNCTION_GUIINIT PairDockDirectory
!define PAIRDOCK_RUN "Software\Microsoft\Windows\CurrentVersion\Run"
Var PairDockLegacy
Var PairDockStart
Var PairDockMachineStart

; auto-launch also supports HKLM when the old application ran elevated.
; Check access before the wizard can offer to remove the original version.
!macro PairDockMachineAccess dir
  ReadRegStr $PairDockMachineStart HKLM "${PAIRDOCK_RUN}" "${PRODUCTNAME}"
  ${If} $PairDockMachineStart == '"${dir}\${MAINBINARYNAME}.exe" --minimized'
  ${OrIf} $PairDockMachineStart == '${dir}\${MAINBINARYNAME}.exe --minimized'
    ; KEY_SET_VALUE | KEY_WOW64_64KEY. Opening the key does not change it
    ; if the user cancels the installer.
    System::Call 'advapi32::RegOpenKeyExW(p 0x80000002, w "${PAIRDOCK_RUN}", i 0, i 0x102, *p .r1) i .r0'
    ${If} $0 = 0
      System::Call 'advapi32::RegCloseKey(p r1)'
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "PairDock starts for all users. Run setup as administrator to change that entry." /SD IDOK
      Abort
    ${EndIf}
  ${Else}
    StrCpy $PairDockMachineStart ""
  ${EndIf}
!macroend

; At this point in Tauri's template the product defines and variables exist.
!macro NSIS_HOOK_PREFINISHPAGE
  Function PairDockDirectory
    StrCpy $PairDockLegacy "$LOCALAPPDATA\${PRODUCTNAME}"
    ${If} $CmdLineInstallDir == ""
    ${AndIf} $INSTDIR == $PairDockLegacy
      StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${PRODUCTNAME}"
    ${EndIf}

    ; Remember ownership before the optional uninstall page removes the
    ; registration. Leave custom installations and unrelated files alone.
    ReadRegStr $0 HKCU "${UNINSTKEY}" "UninstallString"
    ${If} $0 == '"$PairDockLegacy\uninstall.exe"'
    ${AndIf} ${FileExists} "$PairDockLegacy\${MAINBINARYNAME}.exe"
      !insertmacro PairDockMachineAccess "$PairDockLegacy"
      ReadRegStr $PairDockStart HKCU "${PAIRDOCK_RUN}" "${PRODUCTNAME}"
    ${Else}
      StrCpy $PairDockLegacy ""
    ${EndIf}
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${If} ${Silent}
    ; Tauri has already set the output directory to its original default.
    Push $INSTDIR
    Call PairDockDirectory
    Pop $0
    SetOutPath "$INSTDIR"
    ${If} $0 != $INSTDIR
      RMDir "$0"
    ${EndIf}
  ${EndIf}
  ${If} $PairDockLegacy != ""
  ${AndIf} $PairDockLegacy != $INSTDIR
    !insertmacro CheckIfAppIsRunning "$PairDockLegacy\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ${EndIf}
!macroend

!macro PairDockLink link
  !insertmacro IsShortcutTarget "${link}" "$PairDockLegacy\${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "${link}" "$INSTDIR\${MAINBINARYNAME}.exe"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $PairDockLegacy != ""
  ${AndIf} $PairDockLegacy != $INSTDIR
    ReadRegStr $0 HKCU "${UNINSTKEY}" "UninstallString"
    ${If} $0 != '"$INSTDIR\uninstall.exe"'
    ${OrIfNot} ${FileExists} "$INSTDIR\uninstall.exe"
    ${OrIfNot} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      Abort "The new PairDock installation is incomplete. The old files were kept."
    ${EndIf}
    ; Keep StartupApproved intact, including entries disabled by Task Manager.
    ${If} $PairDockStart == '"$PairDockLegacy\${MAINBINARYNAME}.exe" --minimized'
    ${OrIf} $PairDockStart == '$PairDockLegacy\${MAINBINARYNAME}.exe --minimized'
      ClearErrors
      WriteRegStr HKCU "${PAIRDOCK_RUN}" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --minimized'
      ${If} ${Errors}
        Abort "Could not update the PairDock startup entry. The old files were kept."
      ${EndIf}
    ${EndIf}
    ${If} $PairDockMachineStart != ""
      ClearErrors
      WriteRegStr HKLM "${PAIRDOCK_RUN}" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --minimized'
      ${If} ${Errors}
        Abort "Could not update the machine startup entry. The old files were kept."
      ${EndIf}
    ${EndIf}
    !insertmacro PairDockLink "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    !insertmacro PairDockLink "$DESKTOP\${PRODUCTNAME}.lnk"

    ; A junction or short name can refer to the same directory. Only
    ; remove legacy files after proving the two folders are distinct.
    ClearErrors
    GetTempFileName $0 "$INSTDIR"
    ${IfNot} ${Errors}
      ${GetFileName} "$0" $1
      ${IfNot} ${FileExists} "$PairDockLegacy\$1"
        Delete "$PairDockLegacy\${MAINBINARYNAME}.exe"
        Delete "$PairDockLegacy\uninstall.exe"
        Delete "$PairDockLegacy\LICENSE"
        RMDir "$PairDockLegacy"
      ${EndIf}
      Delete "$0"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode != 1
    !insertmacro PairDockMachineAccess "$INSTDIR"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $PairDockMachineStart != ""
    DeleteRegValue HKLM "${PAIRDOCK_RUN}" "${PRODUCTNAME}"
  ${EndIf}
!macroend
