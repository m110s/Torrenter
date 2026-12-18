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
; Probna varijanta „Torrenter WinUI“ (grana windows-winui): sopstveni AppId i folder,
; instalira se pored obične verzije; bez asocijacija (magnet / .torrent ostaju običnoj)
AppId={{6ABEAF55-3901-4333-AC3D-0D90504FCC3D}
AppName=Torrenter WinUI
AppVersion={#AppVersion}
AppVerName=Torrenter WinUI {#AppVersion}
VersionInfoVersion={#AppVersion}
AppPublisherURL=https://github.com/m110s/Torrenter
AppSupportURL=https://github.com/m110s/Torrenter/issues
DefaultDirName={autopf}\Torrenter WinUI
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
UninstallDisplayName=Torrenter WinUI
OutputDir={#OutputDir}
OutputBaseFilename=Torrenter-WinUI-{#BuildTag}-setup
Compression=lzma2/ultra64
SolidCompression=yes
; ISCC je 32-bitni: ultra64 u njegovom procesu javi "Out of memory" — kompresija u
; zasebnom (na 64-bitnom Windows-u 64-bitnom) procesu
LZMAUseSeparateProcess=yes
; Ažuriranje dok aplikacija / njen daemon rade: Restart Manager ih zatvori
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Torrenter WinUI"; Filename: "{app}\torrenter.exe"
Name: "{autodesktop}\Torrenter WinUI"; Filename: "{app}\torrenter.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\torrenter.exe"; Description: "{cm:LaunchProgram,Torrenter WinUI}"; Flags: nowait postinstall skipifsilent
