; 柠檬影视库 LemonTVs Windows 安装程序（Inno Setup 6）。
; 默认装到 {autopf}\LemonTVs（所有用户，需要管理员）；安装开始时可选「仅为我安装」（装到当前用户的程序目录，不需要管理员）。
; 开始菜单快捷方式、可选桌面快捷方式；卸载时询问是否删除数据目录 %APPDATA%\LemonTVs（默认不删）。
;
; 由 scripts/build-windows.sh --installer 调用：
;   ISCC /DAppVersion=1.0.0 /DAppVersionNum=1.0.0 /DArch=x64|arm64 /DSourceDir=<组装好的程序目录> /DOutputDir=<输出目录> LemonTVs.iss
; 静默安装：LemonTVs-<版本>-windows-<架构>-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS [/CURRENTUSER]

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef AppVersionNum
  #define AppVersionNum AppVersion
#endif
#ifndef Arch
  #define Arch "x64"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\LemonTVs-" + AppVersion + "-windows-" + Arch
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif
#if Arch != "x64" && Arch != "arm64"
  #error Arch 只能是 x64 或 arm64
#endif
#define HasChinese FileExists(AddBackslash(CompilerPath) + "Languages\ChineseSimplified.isl")
#define IconFile AddBackslash(SourcePath) + "..\..\assets\icon\LemonTVs.ico"

[Setup]
; AppId 固定不变（升级、卸载靠它识别同一个程序）
AppId={{9F035148-9068-4EAA-891C-E92F5A6523D0}
AppName=柠檬影视库
AppVersion={#AppVersion}
AppVerName=柠檬影视库 {#AppVersion}
AppPublisher=LemonIT.CN
AppPublisherURL=https://github.com/LemonITCN/lemon-tvs
AppSupportURL=https://github.com/LemonITCN/lemon-tvs/issues
AppUpdatesURL=https://github.com/LemonITCN/lemon-tvs/releases
AppCopyright=Copyright (C) 2026 LemonIT.CN
VersionInfoVersion={#AppVersionNum}
VersionInfoProductVersion={#AppVersionNum}
VersionInfoProductName=LemonTVs
VersionInfoDescription=LemonTVs Setup
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog
DefaultDirName={autopf}\LemonTVs
DefaultGroupName=柠檬影视库
DisableProgramGroupPage=yes
DisableReadyPage=yes
UsePreviousAppDir=yes
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
; Windows 10 1809（17763）起
MinVersion=10.0.17763
OutputDir={#OutputDir}
OutputBaseFilename=LemonTVs-{#AppVersion}-windows-{#Arch}-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ShowLanguageDialog=auto
UninstallDisplayName=柠檬影视库
UninstallDisplayIcon={app}\LemonTVs.exe
CloseApplications=yes
RestartApplications=no
#if FileExists(IconFile)
SetupIconFile={#IconFile}
#endif

[Languages]
#if HasChinese
Name: "zh"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
#endif
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
en.DeleteData=Also delete LemonTVs data on this computer?%n%n%1%n%nIt holds the local resource index, channels, settings, saved drive credentials and transfer records. This cannot be undone.
en.StillRunning=LemonTVs is still running. Close it and try again.
en.AppName=LemonTVs
#if HasChinese
zh.DeleteData=同时删除这台电脑上的柠檬影视库数据吗？%n%n%1%n%n里面有本地资源索引、频道、设置、保存的网盘凭据与转存记录，删除后无法恢复。
zh.StillRunning=柠檬影视库还在运行。请先关闭它，再重试。
zh.AppName=柠檬影视库
#endif

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{cm:AppName}"; Filename: "{app}\LemonTVs.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\{cm:AppName}"; Filename: "{app}\LemonTVs.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\LemonTVs.exe"; Description: "{cm:LaunchProgram,{cm:AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
// 界面运行期间持有命名互斥量 Local\LemonTVs-UI；卸载前检查
function InitializeUninstall(): Boolean;
begin
  Result := True;
  if CheckForMutexes('Local\LemonTVs-UI') then
  begin
    if not UninstallSilent then
      MsgBox(CustomMessage('StillRunning'), mbError, MB_OK);
    Result := False;
  end;
end;

// 数据目录默认保留；询问后才删，默认按钮是「否」
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep <> usPostUninstall then
    Exit;
  DataDir := ExpandConstant('{userappdata}\LemonTVs');
  if (not UninstallSilent) and DirExists(DataDir) then
    if MsgBox(FmtMessage(CustomMessage('DeleteData'), [DataDir]), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DelTree(DataDir, True, True, True);
end;
