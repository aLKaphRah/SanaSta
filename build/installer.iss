; SanaSta 安装脚本（Inno Setup 6）
; 支持：全新安装 / 覆盖升级（保留上次安装目录与数据）/ 自动补齐 WebView2 运行时 / 卸载
#define MyAppName "SanaSta"
#define MyAppVersion "2.7.6"
#define MyAppPublisher "SanaSta"
#define MyAppExeName "SanaSta.exe"
#define MyAppId "{{8F3C1D42-7A6B-4E19-9C3D-5B2E7A91F0C4}"

[Setup]
AppId={#MyAppId}
SourceDir=C:\dsh\gal统计\galstats
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; 每用户安装：不需要管理员权限，装到 %LOCALAPPDATA%\Programs\SanaSta
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=output
OutputBaseFilename=SanaSta-{#MyAppVersion}-Setup
SetupIconFile=dist\SanaSta.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; 升级时沿用上次的安装目录、自动关掉正在运行的旧版本
UsePreviousAppDir=yes
CloseApplications=yes
RestartApplications=no
AllowNoIcons=yes
; 卸载时不要删用户数据（数据在 %APPDATA%\SanaSta）
Uninstallable=yes
ChangesAssociations=no
DisableWelcomePage=no
LicenseFile=

[Languages]
Name: "zh"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加任务："; Flags: checkedonce

[Files]
Source: "dist\SanaSta.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\SanaSta.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\icon.png"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\使用说明.md"; DestDir: "{app}"; Flags: ignoreversion isreadme
Source: "dist\MicrosoftEdgeWebview2Setup.exe"; DestDir: "{tmp}"; Flags: deleteafterinstall dontcopy

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\SanaSta.ico"; WorkingDir: "{app}"
Name: "{group}\使用说明"; Filename: "{app}\使用说明.md"
Name: "{group}\卸载 {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\SanaSta.ico"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{tmp}\MicrosoftEdgeWebview2Setup.exe"; Parameters: "/silent /install"; StatusMsg: "正在安装 WebView2 运行时（让界面能正常显示）…"; Check: NeedWebView2
Filename: "{app}\{#MyAppExeName}"; Description: "立即启动 {#MyAppName}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}\EBWebView"

[Code]
// ---- 检测 WebView2 运行时（约 2 秒）----
function WebView2Version(): String;
var
  pv: String;
begin
  Result := '';
  if RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', pv) then
    Result := pv
  else if RegQueryStringValue(HKCU, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', pv) then
    Result := pv;
end;

function NeedWebView2(): Boolean;
var
  v: String;
begin
  v := WebView2Version();
  Result := (v = '') or (v = '0.0.0.0');
end;

procedure ExtractBootstrapper();
begin
  if NeedWebView2() then
    ExtractTemporaryFile('MicrosoftEdgeWebview2Setup.exe');
end;

function InitializeSetup(): Boolean;
begin
  Result := True;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
    ExtractBootstrapper();
end;

// 已有安装时提示"将升级"并保留数据
function InitializeUninstall(): Boolean;
begin
  Result := True;
end;

[UninstallRun]
; 卸载时先关掉程序
Filename: "{cmd}"; Parameters: "/C taskkill /IM SanaSta.exe /F"; Flags: runhidden; RunOnceId: "KillApp"








