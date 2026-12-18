; Inno Setup 6 — Torrenter za Windows.
; Pravi ga CI (.github/workflows/windows.yml); ručno:
;   iscc /DAppVersion=1.0.5 /DStageDir=<folder sa torrenter.exe i bin\> /DOutputDir=<izlaz> torrenter.iss
; StageDir: torrenter.exe, bin\ (transmission-daemon.exe sa svojim DLL-ovima — app ga
; prvo traži tu) i licenses\.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef BuildTag
  #define BuildTag AppVersion
#endif
#ifndef StageDir
  #define StageDir "..\stage"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
AppId={{5B0D3C61-7E2A-4F49-9C1E-2B8A6D4E7F13}
AppName=Torrenter
AppVersion={#AppVersion}
AppVerName=Torrenter {#AppVersion}
VersionInfoVersion={#AppVersion}
AppPublisherURL=https://github.com/m110s/Torrenter
AppSupportURL=https://github.com/m110s/Torrenter/issues
DefaultDirName={autopf}\Torrenter
DisableProgramGroupPage=yes
; Bez administratora (LocalAppData\Programs); dijalog nudi i instalaciju za sve korisnike
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
SetupIconFile=..\assets\torrenter.ico
UninstallDisplayIcon={app}\torrenter.exe
UninstallDisplayName=Torrenter
OutputDir={#OutputDir}
OutputBaseFilename=Torrenter-{#BuildTag}-setup
Compression=lzma2/ultra64
SolidCompression=yes
; ISCC je 32-bitni: ultra64 u njegovom procesu javi "Out of memory" — kompresija u
; zasebnom (na 64-bitnom Windows-u 64-bitnom) procesu
LZMAUseSeparateProcess=yes
; Ažuriranje dok aplikacija / njen daemon rade: Restart Manager ih zatvori
CloseApplications=yes
ChangesAssociations=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "associate"; Description: "Open magnet links and .torrent files with Torrenter"; GroupDescription: "File associations:"

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Torrenter"; Filename: "{app}\torrenter.exe"
Name: "{autodesktop}\Torrenter"; Filename: "{app}\torrenter.exe"; Tasks: desktopicon

; Linux: MimeType x-scheme-handler/magnet + application/x-bittorrent u .desktop fajlu
[Registry]
Root: HKA; Subkey: "Software\Classes\magnet"; ValueType: string; ValueName: ""; ValueData: "URL:Magnet Link"; Flags: uninsdeletekey; Tasks: associate
Root: HKA; Subkey: "Software\Classes\magnet"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Tasks: associate
Root: HKA; Subkey: "Software\Classes\magnet\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\torrenter.exe,0"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\magnet\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\torrenter.exe"" ""%1"""; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Torrenter.torrent"; ValueType: string; ValueName: ""; ValueData: "Torrent file"; Flags: uninsdeletekey; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Torrenter.torrent\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\torrenter.exe,0"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Torrenter.torrent\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\torrenter.exe"" ""%1"""; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.torrent"; ValueType: string; ValueName: ""; ValueData: "Torrenter.torrent"; Flags: uninsdeletevalue; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.torrent\OpenWithProgids"; ValueType: string; ValueName: "Torrenter.torrent"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate

[Run]
Filename: "{app}\torrenter.exe"; Description: "{cm:LaunchProgram,Torrenter}"; Flags: nowait postinstall skipifsilent
