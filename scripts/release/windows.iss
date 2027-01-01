; The Windows installer, compiled by Inno Setup 6 from
; windows.sh, which passes every value below (/D): the names are the
; products' (scripts/brand.sh), never typed here.
;
; One file a person runs: no administrator needed (it installs for their
; account alone, into their own Programs folder), one page with Install, then
; Finish with the app's Launch ticked. It makes a Start menu and a desktop
; shortcut, and Settings › Apps lists it to uninstall. Its links (an
; invitation's Open button) open it: Windows starts it with the link, and an
; app already open takes it (cad-ui's single_instance.rs). So do the
; files it opens (file-types.sh: a part, an assembly, a drawing, an
; algorithmic part, a template, an older .vola), a ProgID each, double-clicked
; or with Open With: Windows starts it with the file's path. A newer
; version installs over an older one: Windows knows the install by AppId,
; which never changes.
; /SHORTCUTS=no installs without the shortcuts (windows.sh's check, silent).
;
;   AppName      the app's name (APP_NAME), its folder, shortcuts and listing
;   AppExe       its program in the folder ($APP_NAME.exe)
;   Scheme       its links' scheme (APP_ID: <scheme>://join?… opens Join My Team)
;   AppVersion   the release's version, as it is written
;   FileVersion  its numbers alone (the installer's file version: x.y.z)
;   Arch         the Windows it installs on (Inno's: x64compatible)
;   Source       the folder windows.sh laid out, installed as it is
;   Icon         the app's icon (cad-app's resources)
;   FileTypes    the [Registry] lines for the files it opens, which windows.sh
;                writes (file-types.sh windows)
;   OutputDir    where the installer goes
;   OutputBase   its file name, without .exe

#ifndef AppName
  #error windows.sh compiles this (scripts/release/windows.sh)
#endif

[Setup]
; Windows' key for the install: never changed, or an update installs beside the
; older one instead of over it
AppId={{6A690693-C51C-49A6-AB56-C308167DBBC7}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExe}
VersionInfoVersion={#FileVersion}
VersionInfoProductName={#AppName}
VersionInfoProductTextVersion={#AppVersion}
; for this account alone: {autopf} is its own Programs folder, no UAC prompt
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
DisableDirPage=yes
DisableProgramGroupPage=yes
ShowLanguageDialog=no
WizardStyle=modern
ArchitecturesAllowed={#Arch}
ArchitecturesInstallIn64BitMode={#Arch}
SetupIconFile={#Icon}
; Explorer is told the files' types changed, so their icons show at once
ChangesAssociations=yes
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBase}
Compression=lzma2/max
SolidCompression=yes

[InstallDelete]
; an update's extensions replace the older ones whole, nothing of theirs left
Type: filesandordirs; Name: "{app}\extensions"
; and its OCCT the older one's: a library it no longer has does not stay
Type: files; Name: "{app}\TK*.dll"

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Registry]
; <scheme>:// links open the app with the link, for this account alone; gone
; with the uninstall
Root: HKCU; Subkey: "Software\Classes\{#Scheme}"; ValueType: string; ValueName: ""; ValueData: "URL:{#AppName}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#Scheme}"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\{#Scheme}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"",0"
Root: HKCU; Subkey: "Software\Classes\{#Scheme}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""
; the files it opens open with it (file-types.sh), for this account alone;
; gone with the uninstall
#include FileTypes

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Check: Shortcuts
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Check: Shortcuts

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
// /SHORTCUTS=no: installed without the Start menu and desktop shortcuts
function Shortcuts: Boolean;
begin
  Result := CompareText(ExpandConstant('{param:shortcuts|yes}'), 'no') <> 0;
end;
