; Setup for Windows, made with Inno Setup 7.1.1 by build.py, which writes the defines and the list of the files.
;
; Per user, no administrator. Setup shows pages and copies files; which folder will do and how it is made ready is
; decided by avalanche-setup (crates/ssx-install), the same rules the launcher has. It is carried in here, unpacked to
; Setup's temporary folder and never installed. From then on the launcher changes the files, and Setup is a rescue.
;
; FROZEN with the first install of 0.5.0, because an uninstaller is never updated: the AppId, what uninstall.iss says,
; the names it deletes, and the words and exit codes of the launcher's --uninstall-info and --uninstall.

#ifndef Version
  #error build.py calls the compiler
#endif

[Setup]
AppId={{BC088E2C-8A58-44C6-8DE1-2B556609C9E0}
AppName=Project Avalanche
AppVersion={#Version}
AppVerName=Project Avalanche {#Version}
AppPublisher=MnkyArts and the Project Avalanche contributors
AppPublisherURL=https://projavalanche.com/
AppSupportURL=https://github.com/MnkyArts/ProjectAvalanche/issues
VersionInfoVersion={#FileVersion}
VersionInfoDescription=Project Avalanche Setup
VersionInfoCopyright=Copyright (c) 2026 MnkyArts and the Project Avalanche contributors (GPL-3.0-or-later)
UninstallDisplayName=Project Avalanche
UninstallDisplayIcon={app}\Project Avalanche.exe
Uninstallable=not IsPortable

PrivilegesRequired=lowest
SetupArchitecture=x64
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; (what Rust's programs need)
MinVersion=10.0

; Windows' guard against links other users made protects an installer with higher rights than theirs; this one has none.
; It would be handed on to the launcher that Setup starts, and there hide a data folder the player has moved by a link.
RedirectionGuard=no

; The folder rules are avalanche-setup's alone.
DefaultDirName={autopf}\Project Avalanche
AppendDefaultDirName=no
DisableDirPage=no
DirExistsWarning=no
AllowUNCPath=yes
AllowNetworkDrive=yes
AllowRootDirectory=yes
UsePreviousAppDir=yes

; The parts an install has and whether it opens our links are read from the install, not from an older Setup's answers.
UsePreviousSetupType=no
UsePreviousTasks=no

DisableWelcomePage=no
DisableProgramGroupPage=yes
ShowLanguageDialog=auto
; A program that runs is asked to end by a page's words; none is closed or killed.
CloseApplications=no
RestartApplications=no
SetupMutex=ProjectAvalancheSetup
; A folder is never left between two builds by a click on Cancel.
AllowCancelDuringInstall=no

SetupIconFile={#Pictures}\setup.ico
WizardStyle=modern dynamic
WizardImageFile={#Pictures}\side.png
WizardSmallImageFile={#Pictures}\corner.png
WizardImageBackColor=#0d1a26
WizardSmallImageBackColor=none

Compression={#Pack}
SolidCompression=yes
LZMAUseSeparateProcess=yes
SourceDir={#SourceFolder}
OutputDir={#OutputFolder}
OutputBaseFilename={#OutputName}
#ifdef SignedUninstallerFolder
SignedUninstaller=yes
SignedUninstallerDir={#SignedUninstallerFolder}
#endif

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl,en.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl,de.isl"

[Types]
Name: "custom"; Description: "-"; Flags: iscustom

[Components]
Name: "game"; Description: "{cm:Part_Game}"; Types: custom; Flags: fixed
Name: "server"; Description: "{cm:Part_Server}"
Name: "tools"; Description: "{cm:Part_Tools}"

[Tasks]
Name: "desktop"; Description: "{cm:Task_Desktop}"; Flags: unchecked; Check: not IsPortable
Name: "links"; Description: "{cm:Task_Links}"; Flags: unchecked

[Dirs]
; (recorded, so the uninstaller takes the folder away when nothing is left in it)
Name: "{app}"; Flags: uninsalwaysuninstall

[Files]
Source: "{#Helper}"; Flags: dontcopy
; None of these is recorded for the uninstaller (uninsneveruninstall): it would delete them by their paths, also through a
; link a player has put there since, and the launcher replaces them all anyway. uninstall.iss deletes by fixed names.
#include FileList

[Icons]
Name: "{userprograms}\Project Avalanche"; Filename: "{app}\Project Avalanche.exe"; WorkingDir: "{app}"; Check: not IsPortable
Name: "{userdesktop}\Project Avalanche"; Filename: "{app}\Project Avalanche.exe"; WorkingDir: "{app}"; Tasks: desktop

[Run]
Filename: "{app}\Project Avalanche.exe"; WorkingDir: "{app}"; Description: "{cm:Run_Start}"; Flags: nowait postinstall skipifsilent
; /START: the launcher has started Setup silently on its own folder and ended itself
Filename: "{app}\Project Avalanche.exe"; WorkingDir: "{app}"; Flags: nowait; Check: StartsAgain

[Code]
#include "folder.iss"
#include "uninstall.iss"
