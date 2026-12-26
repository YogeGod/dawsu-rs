; dawsu! Windows Per-User Installer (Inno Setup 6)
;
; Installs into %LOCALAPPDATA%\Programs\dawsu by default — no admin rights required.
; Override defaults from tools/package-release.ps1 via:
;   ISCC.exe /DMyAppVersion=2.5.0-beta.3 /DMyAppNumericVersion=2.5.0.10003 /DSourceDir=..\dist\stage\windows-x64 /DOutputDir=..\dist\release installer\dawsu.iss

#ifndef MyAppVersion
  #define MyAppVersion "2.5.0-beta.3"
#endif

#ifndef MyAppNumericVersion
  #define MyAppNumericVersion "2.5.0.10003"
#endif

#ifndef SourceDir
  #define SourceDir "..\dist\stage\windows-x64"
#endif

#ifndef OutputDir
  #define OutputDir "..\dist\release"
#endif

#define MyAppName "dawsu!"
#define MyAppPublisher "YogeGod"
#define MyAppURL "https://github.com/YogeGod/dawsu-rs"
#define MyAppExeName "dawsu.exe"

[Setup]
AppId={{8E5F2D61-4C8B-4B97-9E71-3F5D8A9E42C1}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
VersionInfoVersion={#MyAppNumericVersion}
VersionInfoProductVersion={#MyAppNumericVersion}
VersionInfoProductTextVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={autopf}\dawsu
DisableDirPage=no
AlwaysShowDirOnReadyPage=yes
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=dawsu-v{#MyAppVersion}-windows-x64-setup
SetupIconFile=..\apps\native\icons\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
CloseApplications=no
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "assoc_osu"; Description: "Associate .osu beatmap files with {#MyAppName}"; GroupDescription: "File associations (optional):"; Flags: unchecked
Name: "assoc_osz"; Description: "Associate .osz mapset archives with {#MyAppName}"; GroupDescription: "File associations (optional):"; Flags: unchecked
Name: "drummaps"; Description: "Community drum maps and credits (no audio)"; GroupDescription: "Sample packs (installed by default)"
#ifdef HitsoundsDir
Name: "hitsoundpacks"; Description: "Default hitsound packs (audio)"; GroupDescription: "Sample packs (installed by default)"
#endif
#ifdef DrumsDir
Name: "drumpacks"; Description: "Default drum sample packs (audio)"; GroupDescription: "Sample packs (installed by default)"
#endif

[Files]
Source: "{#SourceDir}\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\dawsu_vst3_host.exe"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\PRIVACY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\dawsu-sound-sets\hitsound-packs\drum-maps\*.dawsudrum"; Excludes: "*GGD*,*GetGood*,*Garstka*,*Gartska*"; DestDir: "{code:GetSamplePacksDir}\Drum Maps"; Tasks: drummaps; Flags: onlyifdoesntexist
Source: "..\crates\dawsu-sound-sets\hitsound-packs\CREDITS.md"; DestDir: "{code:GetSamplePacksDir}\Drum Maps"; Tasks: drummaps; Flags: onlyifdoesntexist
#ifdef HitsoundsDir
Source: "{#HitsoundsDir}\*"; DestDir: "{code:GetSamplePacksDir}\Hitsounds"; Tasks: hitsoundpacks; Flags: recursesubdirs onlyifdoesntexist
#endif
#ifdef DrumsDir
Source: "{#DrumsDir}\*"; DestDir: "{code:GetSamplePacksDir}\Drums"; Tasks: drumpacks; Flags: recursesubdirs onlyifdoesntexist
#endif

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autoprograms}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon
Name: "{autoprograms}\{#MyAppName} Drum Maps"; Filename: "{code:GetSamplePacksDir}\Drum Maps"; Tasks: drummaps
#ifdef HitsoundsDir
Name: "{autoprograms}\{#MyAppName} Hitsounds"; Filename: "{code:GetSamplePacksDir}\Hitsounds"; Tasks: hitsoundpacks
#endif
#ifdef DrumsDir
Name: "{autoprograms}\{#MyAppName} Drums"; Filename: "{code:GetSamplePacksDir}\Drums"; Tasks: drumpacks
#endif

[Registry]
; Optional per-user .osu file association (HKA resolves to HKCU in per-user mode)
Root: HKA; Subkey: "Software\Classes\.osu\OpenWithProgids"; ValueType: string; ValueName: "dawsu.Beatmap"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc_osu
Root: HKA; Subkey: "Software\Classes\dawsu.Beatmap"; ValueType: string; ValueName: ""; ValueData: "osu! Beatmap (dawsu!)"; Flags: uninsdeletekey; Tasks: assoc_osu
Root: HKA; Subkey: "Software\Classes\dawsu.Beatmap\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"",0"; Tasks: assoc_osu
Root: HKA; Subkey: "Software\Classes\dawsu.Beatmap\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Tasks: assoc_osu

; Optional per-user .osz file association
Root: HKA; Subkey: "Software\Classes\.osz\OpenWithProgids"; ValueType: string; ValueName: "dawsu.Mapset"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc_osz
Root: HKA; Subkey: "Software\Classes\dawsu.Mapset"; ValueType: string; ValueName: ""; ValueData: "osu! Mapset Archive (dawsu!)"; Flags: uninsdeletekey; Tasks: assoc_osz
Root: HKA; Subkey: "Software\Classes\dawsu.Mapset\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"",0"; Tasks: assoc_osz
Root: HKA; Subkey: "Software\Classes\dawsu.Mapset\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Tasks: assoc_osz

; Chosen Sample Packs folder (mirrors {app}\sample-packs-dir.txt)
Root: HKA; Subkey: "Software\dawsu!"; ValueType: string; ValueName: "SamplePacksDir"; ValueData: "{code:GetSamplePacksDir}"; Flags: uninsdeletevalue; Check: AnySamplePackTaskSelected

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
; Silent auto-update relaunch triggered by dawsu-updater when /relaunch=1 is passed.
Filename: "{app}\{#MyAppExeName}"; Flags: nowait runasoriginaluser; Check: Relaunch

[InstallDelete]
; Builds before the dawsu.exe rename installed dawsu-tauri.exe; remove it on upgrade.
Type: files; Name: "{app}\dawsu-tauri.exe"

[UninstallDelete]
Type: files; Name: "{app}\*.old"
Type: files; Name: "{app}\sample-packs-dir.txt"

[Code]
var
  SamplePacksPage: TInputDirWizardPage;
  LastDefaultPacksDir: String;

function Relaunch: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:relaunch|0}') = '1');
end;

function AnySamplePackTaskSelected: Boolean;
begin
  Result := WizardIsTaskSelected('drummaps');
#ifdef HitsoundsDir
  Result := Result or WizardIsTaskSelected('hitsoundpacks');
#endif
#ifdef DrumsDir
  Result := Result or WizardIsTaskSelected('drumpacks');
#endif
end;

function DefaultSamplePacksDir: String;
begin
  Result := RemoveBackslashUnlessRoot(AddBackslash(WizardDirValue) + 'Sample Packs');
end;

function GetSamplePacksDir(Param: String): String;
var
  CliDir, ChosenDir: String;
begin
  if Assigned(SamplePacksPage) then
  begin
    ChosenDir := Trim(SamplePacksPage.Values[0]);
    if ChosenDir <> '' then
    begin
      Result := RemoveBackslashUnlessRoot(ChosenDir);
      Exit;
    end;
  end;
  CliDir := Trim(ExpandConstant('{param:samplepacksdir|}'));
  if CliDir <> '' then
  begin
    Result := RemoveBackslashUnlessRoot(CliDir);
    Exit;
  end;
  Result := DefaultSamplePacksDir;
end;

procedure SyncDefaultSamplePacksDir;
var
  DefaultDir, CurrentVal: String;
begin
  if not Assigned(SamplePacksPage) then
    Exit;
  DefaultDir := DefaultSamplePacksDir;
  CurrentVal := Trim(SamplePacksPage.Values[0]);
  if (CurrentVal = '') or ((LastDefaultPacksDir <> '') and (CompareText(CurrentVal, LastDefaultPacksDir) = 0)) then
    SamplePacksPage.Values[0] := DefaultDir;
  LastDefaultPacksDir := DefaultDir;
end;

procedure InitializeWizard;
var
  CliDir, PrevDir: String;
begin
  SamplePacksPage := CreateInputDirPage(
    wpSelectTasks,
    'Sample Packs Location',
    'Where should hitsound packs and drum maps be saved?',
    'Choose the folder where dawsu! will install community drum maps, default hitsound packs, and drum sample packs. To use the default folder inside the dawsu! install directory, click Next.',
    False,
    SetupMessage(msgNewFolderName)
  );
  SamplePacksPage.Add('Sample packs folder:');
  LastDefaultPacksDir := '';

  CliDir := Trim(ExpandConstant('{param:samplepacksdir|}'));
  if CliDir <> '' then
    SamplePacksPage.Values[0] := RemoveBackslashUnlessRoot(CliDir)
  else
  begin
    PrevDir := Trim(GetPreviousData('SamplePacksDir', ''));
    if PrevDir <> '' then
      SamplePacksPage.Values[0] := RemoveBackslashUnlessRoot(PrevDir);
  end;
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  if AnySamplePackTaskSelected then
    SetPreviousData(PreviousDataKey, 'SamplePacksDir', GetSamplePacksDir(''));
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := Assigned(SamplePacksPage) and (PageID = SamplePacksPage.ID) and (not AnySamplePackTaskSelected);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if CurPageID = wpSelectDir then
    SyncDefaultSamplePacksDir
  else if Assigned(SamplePacksPage) and (CurPageID = SamplePacksPage.ID) then
  begin
    if Trim(SamplePacksPage.Values[0]) = '' then
      SamplePacksPage.Values[0] := DefaultSamplePacksDir;
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if Assigned(SamplePacksPage) and (CurPageID = SamplePacksPage.ID) then
    SyncDefaultSamplePacksDir;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and AnySamplePackTaskSelected then
    if not SaveStringToFile(
      ExpandConstant('{app}\sample-packs-dir.txt'),
      UTF8Encode(GetSamplePacksDir('') + #13#10),
      False
    ) then
    begin
      Log('Could not save the sample pack folder: ' + GetSamplePacksDir(''));
      SuppressibleMsgBox('Setup could not remember the sample pack folder. In Media, add this folder manually: ' + GetSamplePacksDir(''), mbError, MB_OK, IDOK);
    end;
end;
