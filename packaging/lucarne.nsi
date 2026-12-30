; Installateur Windows, pour l'utilisateur courant : aucun droit d'administrateur.
; makensis -DVERSION=0.1.0 -DEXE=chemin\lucarne.exe -DOUT=Lucarne-Setup.exe packaging/lucarne.nsi
; /S : sans fenêtre. /RELANCE : lance Lucarne à la fin d'une installation sans fenêtre (mises à jour).
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh

!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lucarne"
Name "Lucarne"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Lucarne"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Lucarne"
VIAddVersionKey "FileDescription" "Installation de Lucarne"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "NeverLeOuf"
VIAddVersionKey "LegalCopyright" "MIT License, NeverLeOuf"

!define MUI_ICON "..\assets\lucarne.ico"
!define MUI_UNICON "..\assets\lucarne.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\lucarne.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Lancer Lucarne"
!define MUI_DIRECTORYPAGE_TEXT_TOP "À la première ouverture, Lucarne se pose à côté de ta barre des tâches, sans y toucher. Une fois par jour, elle demande à GitHub s'il existe une nouvelle version ; cela se coupe dans les réglages. Rien sur toi n'est envoyé."
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "French"

; Demande à la barre de se fermer, puis attend au plus cinq secondes qu'elle ait rendu la barre des tâches.
!macro Fermer
  nsExec::Exec '"$INSTDIR\lucarne.exe" quit'
  Pop $0
  StrCpy $1 0
  ${Do}
    System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "Local\LucarneUnique") p.r0'
    ${If} $0 = 0
      ${Break}
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r0)'
    Sleep 100
    IntOp $1 $1 + 1
  ${LoopUntil} $1 >= 50
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Lucarne demande Windows 10 ou 11, en 64 bits." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  ; Un programme en cours ne s'écrase pas, mais se renomme : une note ouverte n'est pas interrompue.
  Delete "$INSTDIR\lucarne.old.exe"
  ClearErrors
  Rename "$INSTDIR\lucarne.exe" "$INSTDIR\lucarne.old.exe"
  ClearErrors
  File "/oname=lucarne.exe" "${EXE}"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "Ferme les fenêtres de Lucarne, puis relance l'installation." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  !insertmacro Fermer
  Delete "$INSTDIR\lucarne.old.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Lucarne.lnk" "$INSTDIR\lucarne.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "Lucarne"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\lucarne.exe"
  WriteRegStr HKCU "${KEY}" "Publisher" "NeverLeOuf"
  WriteRegStr HKCU "${KEY}" "URLInfoAbout" "https://github.com/NeverLeOuf/lucarne"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RELANCE" $1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\lucarne.exe"'
  ${EndIf}
SectionEnd

; Notes et réglages restent dans AppData.
Section "Uninstall"
  !insertmacro Fermer
  Delete /REBOOTOK "$INSTDIR\lucarne.exe"
  Delete /REBOOTOK "$INSTDIR\lucarne.old.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Lucarne.lnk"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lucarne"
SectionEnd
