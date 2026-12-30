; User-local x64 or ARM64 installation. Leave custom projects, preferences and
; other applications' default file handlers alone on install and removal.
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "FileFunc.nsh"
Var PortableUpdate

!define UninstallKey "Software\Microsoft\Windows\CurrentVersion\Uninstall\Tamus.Native"
!define ProgKey "Software\Classes\Tamus.Native"
!define MUI_ICON "tamus.ico"
!define MUI_UNICON "tamus.ico"
!define MUI_ABORTWARNING

Name "Tamus"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Tamus"
InstallDirRegKey HKCU "${UninstallKey}" "InstallLocation"
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Tamus"
VIAddVersionKey "FileDescription" "Установка Tamus"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "© Tamus contributors. GNU GPL v3. Разработали Безридный Илья и Себежко Александр"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\Tamus.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "Russian"

!ifndef ARCH
  !define ARCH "x64"
!endif

Function .onInit
!if "${ARCH}" == "arm64"
  ${IfNot} ${IsNativeARM64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Этот установщик предназначен для Windows на ARM64." /SD IDOK
    Abort
  ${EndIf}
!else
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Для Tamus нужна 64-разрядная Windows 10 или 11." /SD IDOK
    Abort
  ${EndIf}
!endif
  SetRegView 64
  SetShellVarContext current
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/PORTABLE" $1
  ${IfNot} ${Errors}
    StrCpy $PortableUpdate "yes"
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/WAITPID=" $1
  ${IfNot} ${Errors}
    ; Only request SYNCHRONIZE. No polling and no forced termination.
    System::Call 'kernel32::OpenProcess(i 0x00100000, i 0, i r1) p.r2'
    ${If} $2 P<> 0
      System::Call 'kernel32::WaitForSingleObject(p r2, i 60000) i.r3'
      System::Call 'kernel32::CloseHandle(p r2)'
      ${If} $3 != 0
        SetErrorLevel 1
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ClearErrors
FunctionEnd

Section "Tamus"
  SetOutPath "$INSTDIR"
  File "${STAGE}\Tamus.exe"
  File "${STAGE}\tamus-cli.exe"
  File "${STAGE}\RUST.md"
  File "${STAGE}\LICENSE"
  File "${STAGE}\Liberation-OFL.txt"
  File "${STAGE}\Golos-OFL.txt"
  ${If} $PortableUpdate == "yes"
    Return
  ${EndIf}
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Tamus.lnk" "$INSTDIR\Tamus.exe"

  WriteRegStr HKCU "${UninstallKey}" "DisplayName" "Tamus"
  WriteRegStr HKCU "${UninstallKey}" "Publisher" "Безридный Илья и Себежко Александр"
  WriteRegStr HKCU "${UninstallKey}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UninstallKey}" "DisplayIcon" "$INSTDIR\Tamus.exe,0"
  WriteRegStr HKCU "${UninstallKey}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UninstallKey}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UninstallKey}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UninstallKey}" "NoRepair" 1
  WriteRegDWORD HKCU "${UninstallKey}" "NoModify" 1
  WriteRegStr HKCU "${ProgKey}" "" "Проект Tamus"
  WriteRegStr HKCU "${ProgKey}\DefaultIcon" "" "$INSTDIR\Tamus.exe,0"
  WriteRegStr HKCU "${ProgKey}\shell\open\command" "" '"$INSTDIR\Tamus.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.rsf\OpenWithProgids" "Tamus.Native" ""
  WriteRegStr HKCU "Software\Classes\.tamus\OpenWithProgids" "Tamus.Native" ""
  WriteRegStr HKCU "Software\Classes\.ramus\OpenWithProgids" "Tamus.Native" ""
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  Delete "$SMPROGRAMS\Tamus.lnk"
  DeleteRegValue HKCU "Software\Classes\.rsf\OpenWithProgids" "Tamus.Native"
  DeleteRegValue HKCU "Software\Classes\.tamus\OpenWithProgids" "Tamus.Native"
  DeleteRegValue HKCU "Software\Classes\.ramus\OpenWithProgids" "Tamus.Native"
  DeleteRegKey HKCU "${ProgKey}"
  DeleteRegKey HKCU "${UninstallKey}"
  Delete "$INSTDIR\Tamus.exe"
  Delete "$INSTDIR\tamus-cli.exe"
  Delete "$INSTDIR\RUST.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\Liberation-OFL.txt"
  Delete "$INSTDIR\Golos-OFL.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
