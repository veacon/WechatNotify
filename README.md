# 微信通知 WechatNotify

Windows 上的微信新消息桌面提醒。直接读取正在运行的微信会话列表，来消息时在屏幕角落弹出 macOS 风格的卡片，**点一下就能跳回微信**。

纯 Rust 实现，单文件约 353 KB，不需要安装任何运行库。

![单条卡片](docs/screenshot-toast.png)

## 特性

- **macOS 通知风格**：连续曲率圆角、克制的阴影层次、真实头像 + 未读角标
- **多条堆叠**：最多同屏 4 条（可调），间距 / 宽度 / 高度 / 圆角全部可调
- **点开即回微信**：点卡片唤出正在运行的微信窗口，不会多开一个登录窗；悬停暂停倒计时，点右上角 × 只关闭卡片
- **头像是真的**：从微信窗口里把头像抠出来缓存到本地，不是首字母色块
- **不打扰**：群聊、消息免打扰、公众号 / 服务号默认不弹，可以按需打开
- **不重复**：同一条消息只弹一次；只要你没点进去，它也不会反复弹
- **托盘常驻**：任务栏托盘图标，右键菜单可暂停 30 分钟、发测试消息、进设置
- **设置即时生效**：改完就变，不用重启
- **检测更新**：内置更新检查，带国内加速前缀

![多条堆叠](docs/screenshot-stack.png)

## 下载

| 系统 | 安装包（推荐） | 免安装 |
|---|---|---|
| Windows x64 | [WechatNotify-1.1-x64-setup.exe](https://github.com/veacon/WechatNotify/releases/download/v1.1/WechatNotify-1.1-x64-setup.exe) | [WechatNotify-x64.exe](https://github.com/veacon/WechatNotify/releases/download/v1.1/WechatNotify-x64.exe) |
| Windows x86 (32 位) | [WechatNotify-1.1-x86-setup.exe](https://github.com/veacon/WechatNotify/releases/download/v1.1/WechatNotify-1.1-x86-setup.exe) | [WechatNotify-x86.exe](https://github.com/veacon/WechatNotify/releases/download/v1.1/WechatNotify-x86.exe) |
| Windows ARM64 | [WechatNotify-1.1-arm64-setup.exe](https://github.com/veacon/WechatNotify/releases/download/v1.1/WechatNotify-1.1-arm64-setup.exe) | [WechatNotify-arm64.exe](https://github.com/veacon/WechatNotify/releases/download/v1.1/WechatNotify-arm64.exe) |

安装包会创建开始菜单、桌面快捷方式和卸载程序，可选开机自动启动。免安装版直接双击运行即可。

> 下载慢就在链接前面拼加速前缀：
>
> `https://ghfast.top/` + 原始链接
>
> 例如：
> `https://ghfast.top/https://github.com/veacon/WechatNotify/releases/download/v1.1/WechatNotify-1.1-x64-setup.exe`
>
> 备用前缀：`https://gh-proxy.com/`、`https://ghproxy.net/`。程序设置里的「加速下载」开关控制检测更新时是否自动走前缀。

## 使用

> 安装步骤、每个设置项的取值范围、已知限制和排错对照表，见 **[使用说明.md](使用说明.md)**。

1. 先启动微信（需要 4.x 版本，测试于 4.2.1），并让它保持在后台。
2. 运行微信通知，托盘出现图标即已开始监听。
3. 有人给你发消息时，角落会弹出卡片；点卡片直接跳到微信对应会话。
4. 不想看就点卡片右上角的 `×`，或者等它自己消失。

托盘右键菜单：打开微信 / 重新显示最近提醒 / 暂停通知 30 分钟 / 开机自启 / 发送测试消息 / 设置 / 编辑配置 / 退出。

## 设置

打开设置后右上角会常驻一张预览卡，改任何一项都能立刻看到效果，没有「保存」按钮。

![设置界面](docs/screenshot-settings.png)

| 分组 | 项目 | 说明 |
|---|---|---|
| 外观 | 停留时间 | 卡片自动消失的秒数，5–30 |
| | 卡片宽度 / 高度 | 默认 320 × 72 |
| | 卡片圆角 / 头像圆角 | 圆角越大越像 macOS |
| | 最多条数 | 同屏堆叠上限，默认 4 |
| | 条与条间距 | 填 0 就是紧贴 |
| | 弹出位置 | 左上 / 右上 / 左下 / 右下，默认右上 |
| 提醒 | 忽略群聊通知 | 群消息不弹 |
| | 忽略消息免打扰 | 免打扰会话不弹 |
| | 开机自动启动 | 写入当前用户启动项 |
| 测试与更新 | 测试消息（1 条 / 3 条） | 立即弹卡预览，3 条用来试堆叠效果 |
| | 检测更新 | 从 GitHub 取最新版本 |
| | 加速下载 | 走 ghfast.top 等国内镜像 |

配置文件在 `%APPDATA%\WeChatIsland\config.json`，日志在 `%APPDATA%\WeChatIsland\island.log`。

## 常见问题

**来消息不弹窗？**
先确认微信在运行、且设置里没有暂停通知；再看 `island.log` 是否读到会话。首次运行时程序需要把微信进程里一个开关字节从 0 改成 1（退出时还原），如果被安全软件拦了就读不到会话，把程序加入白名单。

**头像显示不出来？**
头像靠截取微信窗口里已渲染的那一行，微信最小化时拿不到。程序会在启动时预热、之后每 30 秒补抓，微信恢复可见后会自动补上；个别会话头像一直空就等下次消息。

**点卡片没跳到微信？**
程序只会唤出已经在运行的微信，不会新开登录窗。如果点了没反应，确认微信没被其他窗口以管理员权限独占。

**卡片挡住别的东西？**
设置里换到另一个角，或者把停留时间调短。

## 更新日志

### v1.1

- **修复点击卡片无法唤出微信**（关键：窗口过程里一个消息分支被通配模式吞掉，导致点击、悬停、关闭按钮、右键菜单全部失效）
- 修复卡片悬停不暂停倒计时、右上角 × 无效、右键菜单弹不出
- 修复设置里预览卡不能拖动
- 设置界面重做：单页等宽两列、−/+ 步进器即时生效、四角药丸两行排列
- 修复检测更新对话框被设置窗口挡住、连点弹出多个对话框
- 修复头像抓取：微信最小化时跳过、恢复后补抓、拒绝写入空白帧
- 图标改为黑底通知卡造型

### v1.0

- Rust 重写，体积从 52.2 MB 降到 333 KB
- 卡片改为 macOS 通知风格
- 提供 x64 / x86 / ARM64 三种架构

## 技术说明

- 纯 Win32 + GDI+ 自绘，无 Electron / Qt / .NET 依赖
- 通过 UI Automation 读取微信会话列表的未读数和预览文字，不上传任何数据，不联网（除检测更新）
- 卡片窗口是分层窗口（layered window），由 8 ms 定时器驱动动画

## 关于

- 项目地址：[veacon/WechatNotify](https://github.com/veacon/WechatNotify)
- 如果这个工具对你有用，**点个 Star 支持一下**，这是我继续维护的动力。

## License

MIT