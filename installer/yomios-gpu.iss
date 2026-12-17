; YOMIOS-显卡名称修改 —— Inno Setup 安装脚本
; 编译: iscc installer\yomios-gpu.iss
; 需要 Inno Setup 6（winget install JRSoftware.InnoSetup）

#define MyAppName "YOMIOS-显卡名称修改"
#define MyAppExeName "yomios-gpu.exe"
#define MyAppVersion "0.0.1"
#define MyAppPublisher "YOMIOS"

[Setup]
AppId={{8F2A5C41-9D3E-4B77-A1C6-2E5F0B7D9A34}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
; 默认装到 Program Files；用户可以在安装向导里改成任意位置
DefaultDirName={autopf}\yomios-gpu
DefaultGroupName={#MyAppName}
; 允许选择"为所有用户安装（需要管理员）"或"仅为我安装"
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=yomios-gpu-setup-{#MyAppVersion}
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
DisableProgramGroupPage=yes
AllowNoIcons=yes

[Languages]
Name: "chinesesimplified"; MessagesFile: "lang\ChineseSimplified.isl"

[Tasks]
Name: "autostart"; Description: "开机自动启动（静默驻留托盘）"; GroupDescription: "附加任务："
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加任务："

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\卸载 {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
; 与程序内"开机自启"开关写的是同一个值（YomiOSGpu），卸载时一并清掉
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "YomiOSGpu"; ValueData: """{app}\{#MyAppExeName}"" --silent"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "立即启动 {#MyAppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; 卸载时把"登录时自动重新应用"的计划任务一并删掉
Filename: "{sys}\schtasks.exe"; Parameters: "/Delete /F /TN YomiOSGpuReapply"; Flags: runhidden; RunOnceId: "DeleteReapplyTask"

[Code]
{ 卸载前关掉正在运行的程序，避免文件被占用 }
function InitializeUninstall(): Boolean;
var
  ResultCode: Integer;
begin
  Result := True;
  if Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    { 忽略结果：没在运行也没关系 }
  end;
end;
