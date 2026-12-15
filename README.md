# 微信通知 WechatNotify

Windows 上的微信新消息桌面提醒。直接读取正在运行的微信会话列表，来消息时在屏幕右上角弹出 macOS 风格的卡片，点一下就能跳到微信。

**纯 Rust 实现，单文件 352 KB，无需安装任何运行库。**

![卡片](docs/screenshot-toast.png)

## 特性

- **右上角弹窗**：macOS 通知风格，圆角卡片 + 真实头像 + 未读角标，5 秒后自动消失
- **多条堆叠**：最多同时显示 4 条，间距、宽高、圆角全可调，悬停暂停计时，点 × 手动关掉
- **点开即回微信**：点卡片唤出正在运行的微信窗口，不会多开一个登录窗
- **头像是真的**：从微信窗口里把头像抠出来缓存，不是首字母色块
- **不打扰**：群聊、消息免打扰、公众号/服务号都不会弹
- **不重复**：同一条消息只弹一次，不会反复通知
- **托盘常驻**：任务栏托盘图标，右键菜单可暂停、发测试消息、进设置
- **设置即时生效**：改完就变，不用重启

![设置](docs/screenshot-settings.png)

## 下载

| 系统 | 安装包（推荐） | 免安装 |
|---|---|---|
| Windows x64 | [WechatNotify-1.0-x64-setup.exe](https://github.com/veacon/WechatNotify/releases/download/v1.0/WechatNotify-1.0-x64-setup.exe) | [WechatNotify-x64.exe](https://github.com/veacon/WechatNotify/releases/download/v1.0/WechatNotify-x64.exe) |
| Windows x86 (32 位) | [WechatNotify-1.0-x86-setup.exe](https://github.com/veacon/WechatNotify/releases/download/v1.0/WechatNotify-1.0-x86-setup.exe) | [WechatNotify-x86.exe](https://github.com/veacon/WechatNotify/releases/download/v1.0/WechatNotify-x86.exe) |
| Windows ARM64 | [WechatNotify-1.0-arm64-setup.exe](https://github.com/veacon/WechatNotify/releases/download/v1.0/WechatNotify-1.0-arm64-setup.exe) | [WechatNotify-arm64.exe](https://github.com/veacon/WechatNotify/releases/download/v1.0/WechatNotify-arm64.exe) |

安装包会创建开始菜单、桌面快捷方式和卸载程序，可选开机自启。

> 下载慢可以用加速前缀，在链接前面拼上即可：
>
> `https://ghfast.top/` + 原始链接
>
> 例如：
> `https://ghfast.top/https://github.com/veacon/WechatNotify/releases/download/v1.0/WechatNotify-1.0-x64-setup.exe`
>
> 备用前缀：`https://gh-proxy.com/`、`https://ghproxy.net/`。程序设置里也有「加速下载」开关，检测更新时会自动走前缀。

## 使用

1. 双击运行，托盘会出现一个灰色底、红色 `1` 的图标
2. 微信来新消息时，右上角弹出卡片
3. 点卡片直接跳到对应微信窗口；不想看就点卡片上的 `×`，或者等它自己消失
4. 右键托盘图标 → 设置，可以调停留时间、卡片宽高、圆角、头像圆角、最多条数、条与条间距

### 设置项

| 项目 | 说明 |
|---|---|
| 停留时间 | 卡片停留几秒，默认 5 |
| 卡片宽度 / 高度 | 默认 320 × 72 |
| 卡片圆角 | 默认 16，越大越圆 |
| 头像圆角 | 默认 7 |
| 最多条数 | 同时最多显示几条，默认 4 |
| 条与条间距 | 两张卡片之间真实可见的缝隙，0 就是贴住 |
| 拖动定位 | 点一下，然后移动鼠标把卡片摆到想要的位置 |
| 忽略群聊 / 忽略免打扰 | 默认都开 |
| 发送 1 条 / 3 条 | 发测试消息看效果 |

## 常见问题

**微信必须是 4.x 版本**，程序靠 UI Automation 读会话列表。

**首次运行会写一小段内存**：微信 4.x 默认不对外暴露无障碍控件树，程序需要把微信进程里一个开关位从 0 改成 1，才能读到会话。只改一个字节，退出时会恢复。这个地址按微信版本缓存，升级微信后会重新探测。

**杀毒软件报警**：程序读写其他进程内存，可能被误判。可以把程序目录加入白名单。

**它会读我的聊天内容吗**：只读会话列表里已经显示在屏幕上的那行预览文字（联系人、消息摘要、时间、未读数），不上传、不落盘（除了头像缓存）。

## 技术实现

- 纯 Win32 + GDI+，用 [`windows`](https://crates.io/crates/windows) crate 调系统 API，没有任何 UI 框架
- 分层窗口（`WS_EX_LAYERED` + `UpdateLayeredWindow`）实现带阴影和圆角的卡片，阴影与轮廓用 2 倍超采样绘制后缩回，边缘没有锯齿
- GDI+ 向带 alpha 的位图画文字会把 alpha 弄脏，所以采用两遍渲染：内容画在不透明位图上，另画一张 alpha 蒙版，最后逐像素合成
- 微信会话读取走 `IUIAutomation` + `RawViewWalker`，需要先激活微信的 `QAccessible` 门字节
- 体积靠 `opt-level="z"` + LTO + `codegen-units=1` + `panic="abort"` + strip 压到 352 KB

## 从源码构建

需要 Rust 1.75+ 和 MSVC 工具链（Visual Studio Build Tools + Windows SDK）。

```powershell
cd rs
cargo build --release            # x64
cargo build --release --target i686-pc-windows-msvc    # x86
cargo build --release --target aarch64-pc-windows-msvc # ARM64
```

打安装包（需要 [Inno Setup 6](https://jrsoftware.org/isdl.php)）：

```powershell
cd installer
ISCC.exe /DArch=x64 /DSrc=..\dist\WechatNotify-x64.exe /DArchAllowed=x64compatible /DArchInstall64=x64compatible setup.iss
```

## 目录结构

```
rs/src/
  main.rs      入口与命令行参数（--preview/--icon/--test/--settings/--uia）
  app.rs       托盘、主循环、消息调度
  toast.rs     分层窗口卡片与堆叠管理
  card.rs      卡片渲染（布局、配色、阴影）
  gdiplus.rs   GDI+ 的最小 FFI 封装
  watcher.rs   UI Automation 读取微信会话
  wake.rs      微信无障碍门字节的探测与热写
  avatar.rs    从微信窗口截图里抠头像
  settings.rs  设置面板
  config.rs    配置读写
  update.rs    检测更新（支持加速前缀）
  icon.rs      程序化绘制托盘图标
  winutil.rs   杂项 Win32 封装
installer/setup.iss   安装包脚本（三架构参数化）
  res/app.rc           图标与版本信息（rc.exe 编译成 app.res，build.rs 链接进 exe）
```

## 更新日志

### v1.0 (2026-12-15)

- Rust 重写，体积从 52.2 MB 降到 352 KB
- 卡片改为 macOS 通知风格：连续曲率圆角、更细的阴影、更弱的字号层级
- 设置面板改为两列布局，去掉风格切换（统一 macOS 风格）
- 修复：设置修改不即时生效、弹窗闪烁、条间距填 0 仍有空隙、卡片淡入半透明
- 提供 x64 / x86 / ARM64 三种架构的安装包与免安装版
- exe 内嵌图标与版本信息（文件属性里显示「微信通知 1.0」）

## License

MIT

