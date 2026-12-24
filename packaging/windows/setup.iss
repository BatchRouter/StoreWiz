#ifndef Version
  #error Version is required
#endif
#ifndef Architecture
  #error Architecture is required
#endif
#ifndef PackageDir
  #error PackageDir is required
#endif
#ifndef OutputDir
  #error OutputDir is required
#endif
#if Architecture == "arm64"
  #define Allowed "arm64"
#else
  #define Allowed "x64os"
#endif

[Setup]
AppId={{9702399E-F99A-4B0E-ADD1-D61C70982AE6}
AppName=StoreWiz
AppVersion={#Version}
AppPublisher=BatchRouter
AppPublisherURL=https://batchrouter.com
AppSupportURL=https://github.com/BatchRouter/StoreWiz/issues
AppUpdatesURL=https://github.com/BatchRouter/StoreWiz/releases
DefaultDirName={localappdata}\Programs\StoreWiz
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableWelcomePage=no
UninstallDisplayIcon={app}\storewiz.exe
PrivilegesRequired=lowest
ArchitecturesAllowed={#Allowed}
ArchitecturesInstallIn64BitMode={#Allowed}
CloseApplications=yes
RestartApplications=no
SetupIconFile=..\..\assets\storewiz.ico
OutputDir={#OutputDir}
OutputBaseFilename=storewiz-windows-{#Architecture}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "{#PackageDir}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\StoreWiz"; Filename: "{app}\storewiz.exe"; WorkingDir: "{app}"

[Run]
; StoreWiz tries again by itself when there is no connection now.
Filename: "{app}\storewiz.exe"; Parameters: "--get-exewiz"; StatusMsg: "Getting ExeWiz, which installs the apps"; Flags: runhidden
Filename: "{app}\storewiz.exe"; Description: "Open StoreWiz"; Flags: nowait postinstall skipifsilent
