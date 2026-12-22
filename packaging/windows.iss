; The installer, from what windows.ps1 put in target\dist\MeeTube. For the user only, no admin.
[Setup]
; Never changes: it is how an update finds the version before it.
AppId={{2D88B13B-C9B6-46F1-A249-84CB4C3D82A7}
AppName=MeeTube
AppVersion={#Version}
AppVerName=MeeTube {#Version}
AppPublisher=MeeTube
DefaultDirName={autopf}\MeeTube
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
DisableDirPage=auto
LicenseFile=..\LICENSE
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\meetube.exe
UninstallDisplayName=MeeTube
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\target\dist
OutputBaseFilename=MeeTube-{#Version}-windows-x64-setup

[Files]
Source: "..\target\dist\MeeTube\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Icons]
Name: "{autoprograms}\MeeTube"; Filename: "{app}\meetube.exe"
Name: "{autodesktop}\MeeTube"; Filename: "{app}\meetube.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\meetube.exe"; Description: "{cm:LaunchProgram,MeeTube}"; Flags: nowait postinstall skipifsilent
; The app updating itself: it is opened again.
Filename: "{app}\meetube.exe"; Flags: nowait skipifnotsilent

[Code]
const WebView2 = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function HasWebView2: Boolean;
var V: String;
begin
  Result := (RegQueryStringValue(HKLM32, 'SOFTWARE\' + WebView2, 'pv', V) or RegQueryStringValue(HKCU, 'Software\' + WebView2, 'pv', V)) and (V <> '') and (V <> '0.0.0.0');
end;

{ Only signing in needs it, and Windows 11 has it, so a word is enough. }
procedure CurStepChanged(Step: TSetupStep);
begin
  if (Step = ssPostInstall) and not HasWebView2 then
    SuppressibleMsgBox('MeeTube is installed. Signing in also needs the WebView2 Runtime from Microsoft, which this PC does not have:' + #13#10 + 'https://developer.microsoft.com/microsoft-edge/webview2/', mbInformation, MB_OK, IDOK);
end;
