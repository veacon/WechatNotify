# 微信通知 · WechatNotify

Windows 上的微信新消息**桌面弹窗通知**。点一下就唤出微信，不跳会话、不多开登录窗。

卡片样式照微信自己的会话列表画：真实头像 + 姓名 + 消息摘要 + 时间 + 红色未读角标，白底圆角，不抢焦点。

> 微信 4.x（Qt 自绘）没有对外通知接口，本项目的做法是用 Windows UI Automation 读会话列表，
> 再用截屏把头像抠出来。实测版本：**微信 4.2.1.52（Weixin.exe）**。

灵感与参考：

- [gitnoikun/wechat-notifier](https://github.com/gitnoikun/wechat-notifier) —— 最初的监听思路
- [flyl1u/fly-island](https://github.com/flyl1u/fly-island) —— 微信提醒的兼容性经验

两个项目都按旧版微信（3.9 的 `WeChat.exe`）设计，在 4.x 上读不到内容，本项目重写了解析层。

## 效果

![弹窗](docs/screenshot-toast.png)

![设置](docs/screenshot-settings.png)

## 下载

| 版本 | 文件 | 适用 |
|---|---|---|
| v1.0.0 | `WechatNotify-1.0.0-x64.exe` | Windows 10 / 11 **x64**，免安装单文件，双击即用 |

- Releases 页：<https://github.com/veacon/WechatNotify/releases/latest>
- **国内加速**（GitHub 直连慢时用这个）：

```
https://ghfast.top/https://github.com/veacon/WechatNotify/releases/download/v1.0.0/WechatNotify-1.0.0-x64.exe
```

备用加速前缀（把上面 `ghfast.top` 换成任意一个即可）：

```
https://gh-proxy.com/https://github.com/...
https://ghproxy.net/https://github.com/...
https://gh.llkk.cc/https://github.com/...
```

> 单文件 exe 首次启动要解包 4~5 秒，之后常驻托盘；不写系统目录，删掉 exe 即可卸载（记得先在托盘退出）。

## 功能

| 项目 | 说明 |
|---|---|
| 弹窗位置 | 默认屏幕右上角；在设置里**直接拖动预览卡**就能改到任意位置，落在上半屏就向下堆叠、下半屏就向上堆叠 |
| 停留时间 | 1~60 秒可调，鼠标悬停时暂停倒计时 |
| 卡片外观 | 长度、高度、卡片圆角、头像圆角都可调 |
| 多条消息 | 每条消息各占一张卡，超过「最多同时显示」后**排队**，前面的自然消失再上，不会把正在显示的卡挤掉 |
| 卡片间距 | 0~40px，按卡片本体计算，设 0 就是紧贴 |
| 提醒范围 | 可关闭群聊提醒、可关闭「消息免打扰」会话 |
| 提示音 | 不额外发声，声音完全交给微信自己 |
| 点击卡片 | 只唤出微信主界面（走 `weixin://` 协议），不点任何会话 |
| 托盘 | 图标常显在任务栏；左键打开设置，双击打开微信，右键菜单含暂停/自启/退出 |
| 设置界面 | 全部改动**即时生效**，没有保存按钮；数值用 −/+ 调 |
| 开机自启 | 写入 `HKCU\...\Run`，可在设置里开关 |

## 怎么用

1. 运行 `微信通知.exe`（单文件，约 52MB，首次启动解包 4~5 秒）
2. 托盘出现灰底红「1」的图标
3. 微信来消息 → 屏幕右上角弹出卡片 → 点卡片唤出微信
4. 左键点托盘图标进设置，改完直接关窗口

配置文件：`%APPDATA%\WeChatIsland\config.json`
日志：`%APPDATA%\WeChatIsland\island.log`
头像缓存：`%APPDATA%\WeChatIsland\avatars\`

## 微信 4.x 的控件结构

```
Window            mmui::MainWindow          （class = Qt51514QWindowIcon）
└ ListControl     mmui::XTableView          名称「会话」
  └ ListItem      mmui::ChatSessionCell     name='张三\n[2条] \n在吗\n16:07\n'
```

解析规则：

- 第 1 行是联系人/群名
- `[N条]` 段是未读条数，无未读时不存在
- 时间单独识别（`16:07` / `昨天 17:52` / `星期X HH:MM` / `12/11`）
- 其余是消息预览（`[图片]` `[语音]` `[链接]` 是微信自带前缀）
- 带「消息免打扰」行的会话标记为静音
- `[草稿]` 开头当作草稿，不提醒

## 怎么判定「来了新消息」

这是最容易出错的环节。只认三种信号：

1. 会话预览的**文字**变了
2. 会话预览的**时间**变了
3. 未读数在**非零**基础上继续累加（同一个人连发同样内容也能认出来）

**不认「未读从 0 变成 1」**。微信在窗口还原、控件树重建的瞬间会把红点读成 0，下一轮又读回 1；
如果把它当新消息，同一条消息只要不去点开，就会一轮轮反复弹。

再加两层兜底：

- 同一会话 1.2 秒内不重复提醒（吞掉读数抖动）
- 应用层按「联系人 + 内容 + 未读数」指纹去重，90 秒内同指纹只弹一次，日志里会记「重复上报已忽略」

首轮只建立基线，不会把历史未读一次性刷出来。

## 真实头像怎么拿

微信不对外提供头像，只能从窗口画面里抠：

1. `PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT=2)` 抓整个微信窗口 —— **被其他窗口遮挡也能拿到真实画面**，只有最小化时是黑的
2. 在会话行左侧 64px 窄条里定位头像方框：取最左非背景列的竖直跨度作为边长，未读角标压在右上角也不会算进外接框
3. 打圆角蒙版，缩放到 96×96
4. 存 `%APPDATA%\WeChatIsland\avatars\<crc32>.png`，命中缓存直接复用

拿不到时用「crc32 取色的圆角方块 + 姓氏」占位，等窗口可见时自动补成真头像。

## 唤回微信（不多开登录窗）

只唤出界面，不跳转会话：

1. 微信进程在跑 → 调 Windows 已注册的 `weixin://` 协议，让微信自己恢复窗口（实测 0.3~0.7 秒、不新增进程、不弹登录页）
2. 进程确实不在 → 才启动客户端
3. 再补 `SwitchToThisWindow`；失败则 `AttachThreadInput` + `SetForegroundWindow` 抢前台

不做合成点击，就不会误点、不会跳错人。

## 读不到控件时的自动唤醒

微信 4.x 的 Qt 在每次无障碍查询前会检查一个 active 字节：

- `0` → UIA 只拿到外壳（根节点 `Qt51514QWindowIcon`、无子节点）
- `1` → 返回完整 `mmui::` 控件树

这个字节会自己关掉（表现就是「窗口在，但读不到任何会话」）。程序读不到时把它热写成 1，控件树立刻物化，**不用重启微信**；退出时恢复原值。

定位方式（不依赖版本表，升级也能重新找到）：

1. 读 `Weixin.dll` 的 PE 节表
2. 在 `.rdata` 里找 `qt.accessibility.core` 字符串，求 RIP 相对引用
3. 匹配 gate 指令形状 `48 85 C9 0F 84 ?? ?? ?? ?? 80 3D <disp32> 00 0F 84`，目标必须落在可写段
4. 按与字符串引用的距离排序，结果按 `版本目录|文件大小|mtime` 缓存

只读 1 字节、写 1 字节，不注入代码、不挂 DLL、不改文件。

> ⚠️ 风险：非官方手段，会临时改动微信进程内存，可能导致客户端异常；微信升级后地址会失效（程序会重扫）。
> 极端情况可能触发账号风控。配置项 `wake_accessibility` 可关闭，关闭后仍有任务栏闪烁提醒。

## 群聊与免打扰

微信的会话项里**没有**群聊标识（ClassName / HelpText / ItemStatus / AriaProperties 全都一样，悬停也没有提示），
所以只能靠预览里的「发送者: 」前缀推断：半角冒号+空格、且前缀不像普通正文（排除「注意: 」「时间: 」等），
同一会话命中两次或名字里带「群」才确认为群，记进 `known_groups.json` 长期生效。

免打扰会话直接看会话项里有没有「消息免打扰」这一行。

## 配置项

`%APPDATA%\WeChatIsland\config.json`

| 键 | 默认 | 说明 |
|---|---|---|
| `poll_interval` | 1.0 | 轮询间隔（秒） |
| `toast_pos` | null | 弹窗左上角坐标 `[x, y]`，null 表示用角落 |
| `toast_corner` | top_right | 角落：`top_right` / `bottom_right` |
| `toast_width` / `toast_height` | 360 / 96 | 卡片长度 / 高度 |
| `toast_radius` / `toast_avatar_radius` | 10 / 6 | 卡片圆角 / 头像圆角 |
| `toast_duration` | 5 | 停留秒数 |
| `toast_max_stack` | 4 | 最多同时显示几条（超出排队） |
| `toast_gap` | 6 | 卡片间距（按卡片本体算） |
| `ignore_groups` / `ignore_muted` | true | 不提醒群聊 / 不提醒免打扰会话 |
| `sound` | false | 保留字段，已不再额外发声（以微信为准） |
| `wake_accessibility` | true | 读不到时热写微信的 Qt 无障碍开关 |
| `flash_fallback` | true | 读不到内容时用任务栏闪烁兜底 |
| `ignore_keywords` | 服务号/订阅号/公众号/微信团队… | 命中即忽略 |

## 稳定性

微信的 UIA 桥很脆，做了四层防护：

1. **缓存列表元素**：定位到 `mmui::XTableView` 后长期复用，每轮只 `GetChildren()` 一次，不再从根节点深遍历（全树遍历是把桥拖垮的主因）
2. **失败退避**：2s → 3s → 4.5s … 最长 20s，恢复后回到 1s
3. **自动唤醒**：树没物化时热写 active 字节
4. **闪烁兜底**：连内容都读不出时，靠 `RegisterShellHookWindow` + `HSHELL_FLASH` 给出「微信有新消息」

窗口定位按「可见优先 + 面积最大」挑，避开 Qt 在 (-32000, -32012) 创建的 160×28 隐藏空壳窗口。

## 已知限制

- 只覆盖会话列表可见的前 8 条左右（微信虚拟化列表），置顶太多会影响覆盖
- 必须停在「微信」页签
- 全屏程序（游戏/全屏视频）压着时无法置前微信
- 微信大版本升级后可能需要更新 `watcher.py` 的解析规则；gate 地址会自动重扫

## 目录结构

```
wechat-island/
├─ run.py                    启动入口
├─ wechat_island/
│  ├─ config.py              配置与路径
│  ├─ watcher.py             4.x 解析 + 新消息判定 + 头像抓取 + 低负载轮询
│  ├─ toast.py               弹窗卡片（纯 QPainter 绘制）+ 堆叠排队
│  ├─ settings.py            设置界面（即时生效 + 拖动定位）
│  ├─ wake.py                Qt 无障碍 active 字节定位与热写
│  ├─ flash.py               任务栏闪烁监听
│  └─ app.py                 单实例、托盘、自启、唤回微信
├─ assets/                   图标、示例头像
├─ tools/                    诊断与自检脚本
└─ docs/                     README 用图
```

## 构建

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\.venv\Scripts\python.exe tools\gen_icon.py
.\.venv\Scripts\python.exe -m PyInstaller --noconfirm --clean --onefile --windowed `
  --name "微信通知" --icon "assets\icon.ico" --add-data "assets;assets" `
  --exclude-module PySide6.QtQml --exclude-module PySide6.QtQuick `
  --exclude-module PySide6.QtSql --exclude-module PySide6.QtDBus `
  run.py
```

调试参数：`--demo`（演示卡片）、`--settings`（启动后自动打开设置）、环境变量 `WXI_DEBUG=1`（打印 SHOW/DISMISS 时间线）。

## 许可

MIT