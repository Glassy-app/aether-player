; Aether Player — Inno Setup 6 script.
; Produces installer/Output/AetherPlayer_Setup.exe from dist/AetherPlayer.

#define AppName "Aether Player"
#define AppVersion "1.1.0"
#define AppPublisher "Aether Player"
#define AppExe "AetherPlayer.exe"

[Setup]
AppId={{8A2C4C7E-6A54-4E3B-9D2F-A1B35C5D9E10}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\AetherPlayer
DefaultGroupName={#AppName}
UninstallDisplayIcon={app}\{#AppExe}
OutputDir=Output
OutputBaseFilename=AetherPlayer_Setup
Compression=lzma2/max
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
ArchitecturesAllowed=x64compatible
WizardStyle=modern
PrivilegesRequired=admin
ChangesAssociations=yes
MinVersion=10.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional icons:"
Name: "assoc_mp4"; Description: "Associate MP4/MKV/WebM"; GroupDescription: "File associations:"; Flags: unchecked
Name: "assoc_other"; Description: "Associate AVI/MOV/TS/M4V/FLV"; GroupDescription: "File associations:"; Flags: unchecked

[Files]
Source: "..\dist\AetherPlayer\AetherPlayer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\AetherPlayer\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\AetherPlayer\LICENSE*.*"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\dist\AetherPlayer\README.txt"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; Register Aether Player in the Applications list.
Root: HKLM; Subkey: "Software\Classes\Applications\{#AppExe}"; ValueType: string; ValueName: ""; ValueData: "{#AppName}"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Classes\Applications\{#AppExe}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe},0"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Classes\Applications\{#AppExe}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""; Flags: uninsdeletekey

; Optional associations (only when the task is selected).
#define ExtList1 "mp4,mkv,webm,m4v"
#define ExtList2 "avi,mov,ts,m2ts,flv,wmv"

[Code]
procedure RegisterExtension(Ext: String);
begin
  RegWriteStringValue(HKEY_LOCAL_MACHINE, 'Software\Classes\' + Ext + '\OpenWithProgids',
    'Applications\AetherPlayer.exe', '');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  I: Integer;
  Ext: String;
  Parts: TArray<String>;
begin
  if CurStep = ssPostInstall then
  begin
    if WizardIsTaskSelected('assoc_mp4') then
    begin
      Parts := '{#ExtList1}'.Split([',']);
      for I := 0 to Length(Parts) - 1 do
        RegisterExtension('.' + Parts[I]);
    end;
    if WizardIsTaskSelected('assoc_other') then
    begin
      Parts := '{#ExtList2}'.Split([',']);
      for I := 0 to Length(Parts) - 1 do
        RegisterExtension('.' + Parts[I]);
    end;
  end;
end;

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Remove portable data folders the app may have created next to the EXE (none by default).
