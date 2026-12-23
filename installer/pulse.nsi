; Pulse installer (NSIS 3, Modern UI 2). Per-user, no administrator rights, unsigned.
;
; Built by scripts/build-installer.ps1, which passes the defines below with /D.
; Everything that names the product comes from this block, so a test build can use another name:
;   PRODUCT_NAME   shown name, install folder, shortcut, uninstall key, Run-key value ("Pulse")
;   SETTINGS_DIR   folder under %APPDATA% that holds settings, and under %LOCALAPPDATA% the updater's
;                  own (defaults to the product name)
;   VERSION        x.y.z
;   VERSION_4      x.y.z.0, for the installer's own file version
;   EXE_SRC        the built pulse-native.exe
;   OUT_FILE       path of the installer to write
;   REPO_ROOT      the repository root (notices and font licences are read from there)
;
; Command line (the first four are what Pulse's updater passes; see apps/native/src/update.rs):
;   /P        passive: a progress bar, no questions, no finish page
;   /S        silent: no window at all (NSIS's own flag)
;   /UPDATE   an update: Pulse starts again only when /R asks for it
;   /R        start Pulse again when done (with /P or /S), with the arguments after /ARGS
;   /ARGS x   the arguments for that start: everything after it on the command line
;   /NORUN    a silent or passive install that is not an update does not start Pulse at the end
; A passive or silent install that fails never waits for a click: it leaves with exit code 2 (and,
; with /R, starts the Pulse that was there again). Every run appends to "%TEMP%\<product> setup.log".

!ifndef PRODUCT_NAME
  !define PRODUCT_NAME "Pulse"
!endif
!ifndef SETTINGS_DIR
  !define SETTINGS_DIR "${PRODUCT_NAME}"
!endif
!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef VERSION_4
  !define VERSION_4 "0.0.0.0"
!endif
!ifndef REPO_ROOT
  !define REPO_ROOT ".."
!endif
!ifndef OUT_FILE
  !define OUT_FILE "${PRODUCT_NAME}-${VERSION}-setup.exe"
!endif
!ifndef EXE_SRC
  !error "pass /DEXE_SRC=<path to pulse-native.exe>"
!endif

!define PUBLISHER "n8builds.dev"
!define EXE_NAME "${PRODUCT_NAME}.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define ICON_FILE "${REPO_ROOT}\apps\native\assets\pulse.ico"

Unicode true
Name "${PRODUCT_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT_NAME}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
ManifestDPIAware true
ManifestSupportedOS all
SetCompressor /SOLID lzma
BrandingText "${PRODUCT_NAME} ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION_4}"
VIAddVersionKey "ProductName" "${PRODUCT_NAME} Setup"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "FileDescription" "${PRODUCT_NAME} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 ${PUBLISHER}"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

Var PassiveMode
Var UpdateMode

!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Start ${PRODUCT_NAME}"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchApp

!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Writes $PLUGINSDIR\close.ps1, which stops the copy of the app that runs from -Dir:
;  1. if the installed exe is version 0.1.0 or later, run it with --quit (hidden) and wait up to 10 s;
;     if that process is still running after 10 s it is ended by its PID (an exe that does not
;     understand --quit would have started normally);
;  2. then, only if a process from that exact folder is still running, end it as a last resort.
; Processes are matched by full executable path, never by image name alone, so a copy running from
; another folder (a dev build, another install) is never touched.
!macro WriteCloseScript
  InitPluginsDir
  FileOpen $0 "$PLUGINSDIR\close.ps1" w
  FileWrite $0 `param([string]$$Dir)$\r$\n`
  FileWrite $0 `$$exe = Join-Path $$Dir '${EXE_NAME}'$\r$\n`
  FileWrite $0 `if (Test-Path -LiteralPath $$exe) {$\r$\n`
  FileWrite $0 `  $$vi = (Get-Item -LiteralPath $$exe).VersionInfo; $$v = $$null$\r$\n`
  FileWrite $0 `  try { $$v = [version]('{0}.{1}.{2}' -f $$vi.FileMajorPart, $$vi.FileMinorPart, $$vi.FileBuildPart) } catch {}$\r$\n`
  FileWrite $0 `  if ($$v -and $$v -ge [version]'0.1.0') {$\r$\n`
  FileWrite $0 `    $$q = Start-Process -FilePath $$exe -ArgumentList '--quit' -WindowStyle Hidden -PassThru$\r$\n`
  FileWrite $0 `    if (-not $$q.WaitForExit(10000)) { Stop-Process -Id $$q.Id -Force -ErrorAction SilentlyContinue }$\r$\n`
  FileWrite $0 `  }$\r$\n`
  FileWrite $0 `}$\r$\n`
  FileWrite $0 `$$mine = @(Get-CimInstance Win32_Process | Where-Object { $$_.ExecutablePath -and ($$_.ExecutablePath -ieq $$exe) })$\r$\n`
  FileWrite $0 `foreach ($$m in $$mine) { Stop-Process -Id $$m.ProcessId -Force -ErrorAction SilentlyContinue; Wait-Process -Id $$m.ProcessId -Timeout 5 -ErrorAction SilentlyContinue }$\r$\n`
  ; Exit code 1 when a process from that folder still runs, so the install never goes on over it.
  FileWrite $0 `$$left = @(Get-CimInstance Win32_Process | Where-Object { $$_.ExecutablePath -and ($$_.ExecutablePath -ieq $$exe) })$\r$\n`
  FileWrite $0 `if ($$left.Count -gt 0) { exit 1 }$\r$\n`
  FileWrite $0 `exit 0$\r$\n`
  FileClose $0
  nsExec::Exec `powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$PLUGINSDIR\close.ps1" -Dir "$INSTDIR"`
  Pop $0
!macroend

; Appends a line to "%TEMP%\<product> setup.log" (and the details list), so a silent run can be
; looked into afterwards.
Function SetupLog
  Exch $0
  Push $1
  DetailPrint "$0"
  ClearErrors
  FileOpen $1 "$TEMP\${PRODUCT_NAME} setup.log" a
  ${IfNot} ${Errors}
    FileSeek $1 0 END
    FileWrite $1 "$0$\r$\n"
    FileClose $1
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; Abort ends the install, but a passive install then stays on its "failed" page until someone
; clicks Close, and nobody does in an update. So passive and silent runs leave at once with exit
; code 2, and start the Pulse that was there again first when /R asked for it.
!macro FailInstall message
  Push "Not installed: ${message}"
  Call SetupLog
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Call RestartApp
    SetErrorLevel 2
    Quit
  ${EndIf}
  Abort "${message}"
!macroend

Function LaunchApp
  Exec '"$INSTDIR\${EXE_NAME}"'
FunctionEnd

; Sets $R0 to everything after "/ARGS " on the command line (the updater appends Pulse's own
; arguments there, quoted as needed), or to "" when there is none. Uses $R1 to $R3.
Function GetArgsTail
  StrCpy $R0 ""
  StrCpy $R1 0
  StrLen $R2 $CMDLINE
  ${While} $R1 < $R2
    StrCpy $R3 $CMDLINE 6 $R1
    ${If} $R3 == "/ARGS "
      IntOp $R1 $R1 + 6
      StrCpy $R0 $CMDLINE "" $R1
      ${Break}
    ${EndIf}
    IntOp $R1 $R1 + 1
  ${EndWhile}
FunctionEnd

; A passive or silent install starts Pulse at the end (the interactive one has a finish page):
; with /R, with the /ARGS arguments; otherwise, unless it is an update or /NORUN is given, with
; none. Exec runs it with the installer's rights, which are the user's (RequestExecutionLevel user).
Function RestartApp
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${IfNot} ${FileExists} "$INSTDIR\${EXE_NAME}"
      Return
    ${EndIf}
    ClearErrors
    ${GetOptions} $CMDLINE "/R" $R0
    ${IfNot} ${Errors}
      Call GetArgsTail
      Push "Starting ${PRODUCT_NAME} again: $\"$INSTDIR\${EXE_NAME}$\" $R0"
      Call SetupLog
      Exec '"$INSTDIR\${EXE_NAME}" $R0'
      Return
    ${EndIf}
    ${If} $UpdateMode <> 1
      ClearErrors
      ${GetOptions} $CMDLINE "/NORUN" $R0
      ${If} ${Errors}
        Call LaunchApp
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

Function .onInit
  StrCpy $PassiveMode 0
  StrCpy $UpdateMode 0
  ClearErrors
  ${GetOptions} $CMDLINE "/P" $0
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $CMDLINE "/UPDATE" $0
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
FunctionEnd

Function SkipIfPassive
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
FunctionEnd

Function .onInstSuccess
  Call RestartApp
FunctionEnd

; A failed install (for one that did not leave through FailInstall) must not leave an update
; without its tray: the Pulse that was there starts again, as /R asked, and a passive run leaves
; with exit code 2 instead of waiting on its "failed" page.
Function .onInstFailed
  Call RestartApp
  ${If} $PassiveMode = 1
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

Section "Install" SEC_MAIN
  SetShellVarContext current
  Push "${PRODUCT_NAME} ${VERSION} setup ($CMDLINE) into $INSTDIR"
  Call SetupLog

  ; An install that died between its two renames (below) leaves no exe but an .exe.old: put it
  ; back first, so the Pulse that was there is never lost.
  ${IfNot} ${FileExists} "$INSTDIR\${EXE_NAME}"
  ${AndIf} ${FileExists} "$INSTDIR\${EXE_NAME}.old"
    Rename "$INSTDIR\${EXE_NAME}.old" "$INSTDIR\${EXE_NAME}"
  ${EndIf}

  !insertmacro WriteCloseScript
  ${If} $0 != 0
    ; Never go on: the exe is replaced by renaming, which works while it runs, so the install
    ; would "succeed" and leave the old version running.
    !insertmacro FailInstall "${PRODUCT_NAME} is running from $INSTDIR and could not be closed (close script: $0)."
  ${EndIf}

  SetOutPath "$INSTDIR"
  ; The uninstaller first: if it cannot be written (the error flag, no dialog), the install stops
  ; before the exe is touched.
  ClearErrors
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  ${If} ${Errors}
    !insertmacro FailInstall "could not write Uninstall.exe."
  ${EndIf}

  ; Writing over a locked exe with File would raise NSIS's Abort/Retry/Ignore box, which waits
  ; for a click that never comes in a passive or silent install. So the exe is replaced by
  ; renaming, in an order that never leaves the folder without an exe:
  ;   1. leftovers of an earlier install go (.exe.old, .exe.new);
  ;   2. the new exe is written as .exe.new (after a probe that the file can be opened);
  ;   3. the old exe is renamed to .exe.old (if that fails, the old exe is untouched);
  ;   4. .exe.new is renamed to the exe (if that fails, .exe.old goes back);
  ;   5. .exe.old is deleted at the end (a failure is harmless: the next install removes it).
  Delete "$INSTDIR\${EXE_NAME}.old"
  Delete "$INSTDIR\${EXE_NAME}.new"
  ClearErrors
  FileOpen $1 "$INSTDIR\${EXE_NAME}.new" w
  ${If} ${Errors}
    !insertmacro FailInstall "could not write ${EXE_NAME}.new."
  ${EndIf}
  FileClose $1
  File "/oname=${EXE_NAME}.new" "${EXE_SRC}"
  ${If} ${FileExists} "$INSTDIR\${EXE_NAME}"
    ClearErrors
    Rename "$INSTDIR\${EXE_NAME}" "$INSTDIR\${EXE_NAME}.old"
    ${If} ${Errors}
      Delete "$INSTDIR\${EXE_NAME}.new"
      !insertmacro FailInstall "could not replace ${EXE_NAME} (is it still running?)."
    ${EndIf}
  ${EndIf}
  ClearErrors
  Rename "$INSTDIR\${EXE_NAME}.new" "$INSTDIR\${EXE_NAME}"
  ${If} ${Errors}
    Rename "$INSTDIR\${EXE_NAME}.old" "$INSTDIR\${EXE_NAME}"
    Delete "$INSTDIR\${EXE_NAME}.new"
    !insertmacro FailInstall "could not put ${EXE_NAME} in place."
  ${EndIf}

  ; Text files: one held open by another program is left as it was, never a dialog.
  SetOverwrite try
  File "${REPO_ROOT}\THIRD-PARTY-NOTICES.md"
  File "${REPO_ROOT}\apps\native\fonts\OFL-Inter.txt"
  File "${REPO_ROOT}\apps\native\fonts\OFL-SpaceGrotesk.txt"
  SetOverwrite on

  ; An update keeps the Start menu as it is, so a shortcut the user removed stays removed.
  ${If} $UpdateMode <> 1
  ${OrIf} ${FileExists} "$SMPROGRAMS\${PRODUCT_NAME}.lnk"
    CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}.lnk" "$INSTDIR\${EXE_NAME}" "" "$INSTDIR\${EXE_NAME}" 0
  ${EndIf}

  SectionGetSize ${SEC_MAIN} $0
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE_NAME},0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  ; The old exe set aside above is no longer needed (a failure to delete it is harmless).
  Delete "$INSTDIR\${EXE_NAME}.old"
  Push "Installed ${PRODUCT_NAME} ${VERSION}"
  Call SetupLog
  ${If} $PassiveMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  !insertmacro WriteCloseScript

  Delete "$INSTDIR\${EXE_NAME}"
  Delete "$INSTDIR\${EXE_NAME}.old"
  Delete "$INSTDIR\${EXE_NAME}.new"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.md"
  Delete "$INSTDIR\OFL-Inter.txt"
  Delete "$INSTDIR\OFL-SpaceGrotesk.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}.lnk"

  ; "Start with Windows" belongs to the app; remove its value only if it points into this folder.
  ReadRegStr $0 HKCU "${RUN_KEY}" "${PRODUCT_NAME}"
  ${If} $0 != ""
    System::Call 'shlwapi::StrStrIW(w r0, w "$INSTDIR") p .r1'
    ${If} $1 != 0
      DeleteRegValue HKCU "${RUN_KEY}" "${PRODUCT_NAME}"
    ${EndIf}
  ${EndIf}

  DeleteRegKey HKCU "${UNINSTALL_KEY}"

  ; The updater's own folder (apps/native/src/update/stage.rs): its log, what it remembers and a
  ; setup kept for the next start. Nothing in it is the user's, so it always goes; its parent goes
  ; only when that leaves it empty.
  RMDir /r "$LOCALAPPDATA\${SETTINGS_DIR}\update"
  RMDir "$LOCALAPPDATA\${SETTINGS_DIR}"

  ; Settings stay unless asked for; a silent uninstall keeps them.
  IfFileExists "$APPDATA\${SETTINGS_DIR}\*.*" 0 done
  MessageBox MB_YESNO|MB_DEFBUTTON2|MB_ICONQUESTION "Also remove your ${PRODUCT_NAME} settings?" /SD IDNO IDNO done
  RMDir /r "$APPDATA\${SETTINGS_DIR}"
  done:
SectionEnd
