; The Windows installer (Inno Setup 6), built by .github/workflows/release.yml:
;   iscc /DAppVersion=0.1.0 /DBinDir=<folder with the .exe files> /O<output folder> tools\windows\sumi.iss
; Per-user install (no administrator needed): the programs in %LOCALAPPDATA%\Programs\sumi, Start menu entries,
; an uninstaller, and the projects opened by a double click (optional, on by default). sumi-e has no file type of its
; own here: its .sumi-proj is already the designer's, so it is opened from sumi-e's File > Open.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef BinDir
  #define BinDir "..\..\target\release"
#endif

[Setup]
AppId={{6C1F3E52-8E0B-4B7A-9D3E-5A2F1C7B9E40}
AppName=sumi
AppVersion={#AppVersion}
AppVerName=sumi {#AppVersion}
DefaultDirName={autopf}\sumi
DefaultGroupName=sumi
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
ChangesAssociations=yes
OutputBaseFilename=sumi-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\sumi-designer.exe

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.Assoc=Abrir los proyectos con doble clic (.designer-proj, .ce5…)
en.Assoc=Open projects with a double click (.designer-proj, .ce5…)
es.Project=Proyecto de sumi-designer
en.Project=sumi-designer project
es.Struct=Estructura de estru3D
en.Struct=estru3D structure

[Tasks]
Name: "assoc"; Description: "{cm:Assoc}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#BinDir}\sumi-designer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\estru3d.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\sumi-e.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\sumi-designer"; Filename: "{app}\sumi-designer.exe"
Name: "{group}\estru3D"; Filename: "{app}\estru3d.exe"
Name: "{group}\sumi-e"; Filename: "{app}\sumi-e.exe"
Name: "{autodesktop}\sumi-designer"; Filename: "{app}\sumi-designer.exe"; Tasks: desktopicon
Name: "{autodesktop}\estru3D"; Filename: "{app}\estru3d.exe"; Tasks: desktopicon
Name: "{autodesktop}\sumi-e"; Filename: "{app}\sumi-e.exe"; Tasks: desktopicon

[Registry]
; the file types (HKA: the user's or the machine's classes, as the install)
Root: HKA; Subkey: "Software\Classes\sumi.designer.project"; ValueType: string; ValueData: "{cm:Project}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\sumi.designer.project\DefaultIcon"; ValueType: string; ValueData: "{app}\sumi-designer.exe,0"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\sumi.designer.project\shell\open\command"; ValueType: string; ValueData: """{app}\sumi-designer.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\sumi.estru3d.structure"; ValueType: string; ValueData: "{cm:Struct}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\sumi.estru3d.structure\DefaultIcon"; ValueType: string; ValueData: "{app}\estru3d.exe,0"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\sumi.estru3d.structure\shell\open\command"; ValueType: string; ValueData: """{app}\estru3d.exe"" ""%1"""; Tasks: assoc
; the extensions
Root: HKA; Subkey: "Software\Classes\.designer-proj\OpenWithProgids"; ValueType: string; ValueName: "sumi.designer.project"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.designer-proj"; ValueType: string; ValueData: "sumi.designer.project"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.designer-projz\OpenWithProgids"; ValueType: string; ValueName: "sumi.designer.project"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.designer-projz"; ValueType: string; ValueData: "sumi.designer.project"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.designer-projx\OpenWithProgids"; ValueType: string; ValueName: "sumi.designer.project"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.designer-projx"; ValueType: string; ValueData: "sumi.designer.project"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.sumi-proj\OpenWithProgids"; ValueType: string; ValueName: "sumi.designer.project"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.sumi-proj"; ValueType: string; ValueData: "sumi.designer.project"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.ce5\OpenWithProgids"; ValueType: string; ValueName: "sumi.estru3d.structure"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.ce5"; ValueType: string; ValueData: "sumi.estru3d.structure"; Flags: uninsdeletevalue; Tasks: assoc

[Run]
Filename: "{app}\sumi-designer.exe"; Description: "{cm:LaunchProgram,sumi-designer}"; Flags: nowait postinstall skipifsilent
