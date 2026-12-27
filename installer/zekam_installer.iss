; Zekam — Production Windows Installer (Inno Setup 6)
#define MyAppName "Zekam"
#define MyAppFullName "Zekam"
#define MyAppVersion "1.3.0"
#define MyAppPublisher "Zekam"
#define MyAppExeName "Zekam.exe"

[Setup]
AppId={{8D6B5E2A-4C71-4F2A-9B0E-6A4B3C8D1E9F}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppFullName}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
OutputDir=E:\Zekam\Dist
OutputBaseFilename=Zekam-Setup
SetupIconFile=E:\Zekam\zekam.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=force
RestartApplications=no

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; GroupDescription: "Дополнительно:"
Name: "installapkfolder"; Description: "Сохранить Android APK в папку программы (для установки на смартфон)"; GroupDescription: "Дополнительно:"

[Files]
Source: "E:\Zekam\Zekam.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\zekam.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\softcam.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\onnxruntime.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\rvm_mobilenetv3.onnx"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\msvcp140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\vcruntime140_1.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\avcodec-62.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\avformat-62.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\avutil-60.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\swresample-6.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\swscale-9.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "E:\Zekam\adb\*"; DestDir: "{app}\adb"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "E:\Zekam\Dist\Zekam.apk"; DestDir: "{app}"; Flags: ignoreversion; Tasks: installapkfolder
Source: "E:\Zekam\Dist\ZekamDiscord.plugin.js"; DestDir: "{app}\BetterDiscord"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\zekam.ico"
Name: "{group}\Удалить {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\zekam.ico"; Tasks: desktopicon

[Registry]
; Set clean friendly camera name "Zekam" right after softcam.dll registration
Root: HKLM; Subkey: "SOFTWARE\Classes\CLSID\{{860BB310-5D01-11d0-BD3B-00A0C911CE86}}\Instance\AWC Virtual Cam"; ValueType: string; ValueName: "FriendlyName"; ValueData: "Zekam"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Classes\CLSID\{{7CE53ADD-BFF6-4B6F-8E16-1F9C6F9189C2}}"; ValueType: string; ValueName: ""; ValueData: "Zekam"

[Run]
; Register DirectShow virtual camera driver silently with admin rights
Filename: "{sys}\regsvr32.exe"; Parameters: "/s ""{app}\softcam.dll"""; StatusMsg: "Регистрация виртуальной камеры Zekam..."; Flags: runhidden waituntilterminated
; Re-apply friendly name after regsvr32 creates the key
Filename: "{sys}\reg.exe"; Parameters: "add ""HKLM\SOFTWARE\Classes\CLSID\{{860BB310-5D01-11d0-BD3B-00A0C911CE86}}\Instance\AWC Virtual Cam"" /v FriendlyName /t REG_SZ /d ""Zekam"" /f"; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Description: "Запустить {#MyAppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\regsvr32.exe"; Parameters: "/u /s ""{app}\softcam.dll"""; RunOnceId: "UnregZekamCam"; Flags: runhidden waituntilterminated
