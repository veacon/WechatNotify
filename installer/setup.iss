; 微信通知 WechatNotify 安装脚本
; 用 ISCC.exe /DArch=x64 /DSrc=..\dist\WechatNotify-x64.exe /DArchAllowed=x64compatible setup.iss 编译

#ifndef Arch
  #define Arch "x64"
#endif
#ifndef Src
  #define Src "..\dist\WechatNotify-x64.exe"
#endif
#ifndef ArchAllowed
  #define ArchAllowed "x64compatible"
#endif
#ifndef ArchInstall64
  #define ArchInstall64 "x64compatible"
#endif

#define AppName "微信通知"
#define AppVer "1.1"
#define AppPub "veacon"
#define AppExe "WechatNotify.exe"

[Setup]
AppId={{8F3C1A62-4B7E-4D2A-9E11-{#Arch}}}
AppName={#AppName}
AppVersion={#AppVer}
AppVerName={#AppName} {#AppVer}
AppPublisher={#AppPub}
AppPublisherURL=https://github.com/veacon/WechatNotify
AppSupportURL=https://github.com/veacon/WechatNotify
AppUpdatesURL=https://github.com/veacon/WechatNotify/releases
DefaultDirName={autopf}\WechatNotify
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
OutputDir=..\dist
OutputBaseFilename=WechatNotify-{#AppVer}-{#Arch}-setup
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#ArchInstall64}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
MinVersion=10.0
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加任务:"; Flags: unchecked
Name: "autostart"; Description: "开机自动启动"; GroupDescription: "附加任务:"

[Files]
Source: "{#Src}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\卸载 {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon
Name: "{userstartup}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: autostart

[Run]
Filename: "{app}\{#AppExe}"; Description: "立即运行 {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{cmd}"; Parameters: "/c taskkill /im {#AppExe} /f"; Flags: runhidden; RunOnceId: "KillApp"

[UninstallDelete]
Type: filesandordirs; Name: "{userappdata}\WeChatIsland"