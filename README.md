# 逃离塔科夫服务状态监控（Rust + GPUI）

用 Rust 复刻原 PowerShell 脚本 `1塔科夫更新.ps1`，并增加 **GPUI 桌面界面**、完成提醒、按键暂停和注册表配置。

GitHub 仓库：<https://github.com/lxgz12345/tarkov-status-monitor>

紧凑主界面（只显示结果）：

![紧凑主界面：服务状态标签页与九项服务结果](docs/main.png)

设置标签页（直接内嵌在同一个窗口）：

![设置标签页：检查间隔与多通道提醒设置](docs/settings.png)

## 功能

- **简洁的 GPUI 主界面**：类似 Qt `QTabWidget` 的紧凑窗口（440×600 逻辑像素），包含“服务状态”“设置”“关于”三个标签页。“服务状态”只展示九项服务的正常/异常结果和两行摘要。
- **设置直接内嵌在“设置”标签页**：不需要再打开第二个窗口；检查间隔、四种提醒通道、Webhook/Server酱字段、保存和测试提醒按钮都在标签页里。设置内容较长时只在标签页内部滚动。
- **关于页**：顶部增加“关于”标签页，说明制作模型（DeepSeek-V4.1-Flash-1214）、可点击的官方数据来源链接与开源地址、官方状态更新延迟与适用场景。
- **同款 EXE 图标**：从参考的“新版塔科夫全自动健身房软件版（可以自定义延迟）.exe”中提取主图标组，保留 16/32/48/64/128/256 六种尺寸，嵌入两个 EXE 并作为窗口图标。
- **控制台模式保留**：原有 `run`、`config`、`test-notify` 子命令仍可使用，适合脚本或习惯控制台的场景。
- 每 `IntervalSeconds` 秒请求 `https://status.escapefromtarkov.com/api/services`，显示“检查次数”和全部服务状态。
- 状态 `0` 显示绿色，非 `0` 显示红色；某服务从异常恢复为正常时播放 `1000 Hz / 300 ms` 短鸣（保留原脚本行为）。
- 存在异常服务时继续按间隔检查；网络失败或接口错误不会退出，会显示错误后下一轮重试，也不会误发完成提醒。
- 全部服务 `status == 0` 时显示“所有服务正常！”及当前 `yyyy-MM-dd HH:mm:ss`，然后发送完成提醒。
- 完成提醒支持四种 **可任意组合、同时启动** 的方式：Windows 系统通知、音效、自定义 Webhook、Server酱 Max。
- 控制台完成后默认显示 `请按任意键继续. . .` 并等待任意键；GUI 在完成后不会退出，会停留在结果页，可重新开始或关闭窗口。
- 运行配置、密钥和模板只保存在当前用户注册表 `HKCU\Software\TarkovStatusMonitor`，程序运行时不创建本地配置文件、缓存或日志文件。

## 环境与构建

Windows 10/11，使用 MSVC Rust 工具链（本机 `rustc 1.101.0`、Cargo `1.101.0`）。

界面基于 **GPUI Kit `1.1.0`**，其内部使用官方 **`gpui` crate `0.3.0`**（crates.io 上 `gpui` 当前最新发布版本）。`1.1.0` 是 GPUI Kit / GPUI Component 的版本号，不是 `gpui` crate 的版本号。API 按 [gpui-kit.com 1.1.0 最新文档](https://gpui-kit.com/docs/getting-started.md) 编写。

```powershell
git clone https://github.com/lxgz12345/tarkov-status-monitor.git
cd tarkov-status-monitor

# 如果 crates.io 网络不通，可临时设置本地代理（示例端口，按实际代理修改）
$env:HTTP_PROXY = "http://127.0.0.1:7890"
$env:HTTPS_PROXY = "http://127.0.0.1:7890"

cargo build --release
```

会生成两个可执行文件：

| 程序 | 说明 |
| --- | --- |
| `target\release\tarkov-status-monitor-gui.exe` | **推荐**。GPUI 桌面界面，Windows GUI 子系统，不弹出黑色控制台窗口 |
| `target\release\tarkov-status-monitor.exe` | 控制台程序，保留 `run` / `config` / `test-notify` 子命令 |

```powershell
# 启动 GPUI 界面（也可以直接双击 tarkov-status-monitor-gui.exe）
.\target\release\tarkov-status-monitor-gui.exe

# 开发时：Cargo.toml 的 default-run 已指向 GUI
cargo run --release

# 控制台模式
.\target\release\tarkov-status-monitor.exe run
```

运行时的状态接口、Webhook 和 Server酱请求会遵循 `HTTP_PROXY` / `HTTPS_PROXY` / `NO_PROXY` 环境变量以及系统代理。若 Webhook 是本机地址而同时设置了代理，可把 `127.0.0.1,localhost` 加入 `NO_PROXY`。

## GPUI 桌面界面

界面打开后会读取注册表配置并**自动开始监控**，与原脚本启动即检查的行为一致。因此，如果注册表已经启用了提醒且当前所有服务正常，打开界面后会立即发送一次完成提醒。

### 服务状态标签页：只显示结果

主窗口仿照 Qt 草图：

- 顶部只有标题“逃离塔科夫 更新状态监控”。
- 标题下方是 `QTabWidget` 风格的三个标签：**服务状态** / **设置** / **关于**。所有内容都在同一个窗口中切换，不创建第二个顶层窗口。
- **服务状态**页只保留：
  - 一个带细边框的列表，九项服务各占一行：左侧是带浅色底方块的 **✓（正常）/ ✕（异常）** 图标，中间服务名称，右侧“正常/异常”。正常为绿色，异常为红色；不会在主界面堆叠大卡片、指标和大段说明。
  - 列表下方两行小字摘要：当前阶段（“正在检查服务状态…”、“存在异常服务（N 项），继续监控中”、“所有服务正常！”等）；下一行显示检查次数、完成时间/上次检查时间，以及“下次检查 N 秒后”或“提醒 N 个通道已同时发送 · x.xx 秒”等结果。
  - 摘要右侧只在需要时放一个轻量文字动作：“停止”（等待/检查中）或“开始检查/重新检查”（结束/停止后）。发送提醒期间显示“正在同时发送提醒…”，不出现多余按钮。
- 检查失败时在摘要下方显示一行红色错误摘要，并自动等待下一次重试。
- 完成后不会退出或要求按键：窗口保持在“所有服务正常！”及完成时间上，可以点“重新检查”再跑一轮，也可以直接关闭窗口。
- 列表区域在窗口缩小或内容变多时自动出现纵向滚动。

### 设置标签页（表单内嵌在同一个窗口）

- 点击“设置”标签直接在同一窗口显示完整设置，不再弹出独立窗口。
- 设置页保持紧凑：
  - 第一行是检查间隔输入框和“秒”单位；允许范围改为 **30–86400 秒**（默认 60 秒），最小 30 秒用于保护官方接口。
  - “完成提醒”标题行右侧显示“已保存 / 有未保存修改”状态。
  - 系统通知、音效、自定义 Webhook、Server酱 Max 是四行紧凑的开关；可多选，同时启用多个提醒通道。
  - 只在某个通道启用时才展开其字段（WAV 路径、Webhook URL/请求头/模板、ServerChan SendKey），放在浅色内嵌面板里。
  - 底部固定按钮：“发送测试提醒”“保存设置”；测试后的各通道结果卡片与提示显示在按钮上方。
- 设置页在内容超出窗口高度时（例如同时启用全部四个通道）只在标签页内部滚动，主窗口标题、标签和底部操作按钮保持固定可见。默认的三通道配置（系统通知 + 音效 + Server酱）可以在当前窗口中完整显示。
- “保存设置”把当前表单写入注册表，并立即刷新主窗口保存的配置摘要；若监控正在进行，当前这一轮仍使用启动时的配置，服务状态页底部会提示“设置已更新 · 重新检查后生效”，点击“停止”或结束后点“重新检查”即使用新配置。
- “发送测试提醒”和“重新检查”都会先保存当前表单；校验失败时不会保存并会在设置页底部显示错误。
- 设置页的控件和摘要全部在同一个 GPUI 窗口内；程序不会为此创建第二个窗口或额外进程。

### 关于标签页

![关于标签页：制作说明、蓝色可点击数据来源与开源地址](docs/about.png)

- 顶部第三个标签“关于”展示：
  - “本软件由 DeepSeek-V4.1-Flash-1214 制作。”
  - “数据来源：`https://status.escapefromtarkov.com`”，是蓝色、带下划线、可点击的链接，点击后用默认浏览器打开官方网站。
  - “官网状态更新有延迟（数分钟到数小时不等）。”
  - “因此，本软件通常用于正在玩其他游戏、不方便登录游戏时查看服务状态。”
  - “开源地址：`https://github.com/lxgz12345/tarkov-status-monitor`”，同样是蓝色、带下划线、可点击的链接。
- 关于页不显示保护提示；程序内部仍把检查间隔下限收紧为 30 秒（范围 `30–86400` 秒，默认 60 秒），CLI `config set --interval`、GUI 设置输入和注册表读取都会执行这个下限。

### 图标

- `resources/icon.ico` 直接从参考 EXE 的资源中提取，包含 16/32/48/64/128/256 六个 32 位图标帧；源 EXE 中的两个 4 位旧式回退图标不是主图标，未采用。
- `build.rs` 通过 `winresource` 把该 ICO 嵌入 `tarkov-status-monitor-gui.exe` 和 `tarkov-status-monitor.exe`；`resources/icon.png` 是同一 256×256 帧的 PNG 预览，运行时作为 `WindowOptions.icon` 使用。
- 已验证两个发布 EXE 提取出的 256×256 图标与源 EXE 的 256×256 图标像素哈希完全一致。
- 图标资源是按需求从参考 EXE 复用的第三方素材，其权利归原权利人所有，不包含在本项目的 MIT 代码许可范围内。

几个细节：

- 打开/保存设置不会发送通知，只有“发送测试提醒”或监控检查到全部正常并发完成提醒时才会发送。
- 界面的“音效”文件留空时使用 Windows 默认提示音；输入自定义 WAV 路径即可替换。占位文字“例如：C:\Windows\Media\notify.wav”只是示例，不是已填写值。
- ServerChan SendKey 输入框是密码框，读取配置后不会回显明文；留空表示保持注册表里已保存的 Key，输入 `none` 表示清除，输入新值表示替换。环境变量 `SERVERCHAN_SENDKEY` 始终优先。
- GUI 不使用控制台的“按任意键暂停”；注册表中的 `PauseOnExit` / `PausePrompt` 只影响控制台模式，GUI 保存配置时会保留这两项原值。
- GPUI 的 UIA 可访问性树会为标签页、文字动作、输入框和开关提供名称（如“标签页 设置”“启用系统通知提醒”“重新检查”），便于键盘辅助技术和 UI 自动化测试。

## 多通道同时提醒

`NotifyMethods` 中启用的通道不是串行依次发送，而是**各自在一个线程中同时启动**：

1. 所有启用通道在同一时刻开始（系统通知、播放音效、Webhook 请求、Server酱请求互不等待）。
2. 每个通道有独立的成功/失败结果；单个通道失败或超时不会影响其他通道，也不会跳过暂停提示。
3. 收集结果时仍按固定顺序显示：系统通知 → 音效 → Webhook → Server酱 Max。
4. 结果里的“并行 x.xx 秒”是等待所有通道完成的总耗时，约等于最慢通道的耗时，而不是各通道耗时之和。

GUI 的“发送测试提醒”和完成提醒、CLI 的 `test-notify` 和 `run` 共用同一个并发发送器。新增的单元测试用一道“必须收齐两个请求才响应”的本地屏障服务器验证了并发调度：如果顺序发送会等待到超时。

## 控制台模式

不带子命令的 `tarkov-status-monitor.exe` 仍是原来的控制台监控；GUI 使用单独的 `tarkov-status-monitor-gui.exe`。

默认启动（控制台）：

```powershell
.\target\release\tarkov-status-monitor.exe
```

全部正常时输出示例：

```text
检查次数: 1
Website             : 0
Forum               : 0
...
Inventory operations: 0

所有服务正常！
当前时间：2026-12-27 01:00:38

正在发送完成提醒...
[系统通知] 成功：已请求 Windows 系统通知
[音效] 成功：已播放系统提示音

请按任意键继续. . .
```

`run` 可临时覆盖注册表设置，但不会写回注册表：

```powershell
# 本次运行不显示暂停、不发送完成提醒
.\target\release\tarkov-status-monitor.exe run --no-pause --notify none

# 本次运行只使用系统通知和音效
.\target\release\tarkov-status-monitor.exe run --notify "system,sound"

# 即使注册表关闭了暂停，本次运行也强制暂停
.\target\release\tarkov-status-monitor.exe run --pause
```

`--notify` 可选值：`system`、`sound`、`webhook`、`serverchan`，多个用逗号分隔，`none` 表示全部关闭。

完成提醒中某个通道失败不会阻止其他通道发送，也不会跳过暂停提示；全部正常完成后若任意提醒失败，退出码为 `1`，否则为 `0`。恢复时的短鸣是原脚本的独立行为，不能被 `--notify none` 关闭。

## 配置（只写注册表）

GUI 和 CLI 共用同一份注册表配置：

```text
HKCU\Software\TarkovStatusMonitor
```

没有注册表项时使用代码内默认值。`config set` 修改并写入注册表；`config show` 显示合并默认值后的当前生效配置；`config reset` 删除整个注册表项并恢复默认值：

```powershell
.\target\release\tarkov-status-monitor.exe config show
.\target\release\tarkov-status-monitor.exe config set --interval 30 --pause on
.\target\release\tarkov-status-monitor.exe config reset
```

`config show` 不打印密钥和 Webhook 请求头值，也会隐藏 Webhook URL 的路径和查询参数。

### 可用选项

```text
config set
  --interval <SECONDS>            检查间隔，30–86400 秒（默认 60；最小 30 秒用于保护官方接口）
  --pause <on|off>                控制台模式全部正常后是否暂停等待按键
  --prompt <TEXT>                 控制台暂停提示文字
  --notify <METHODS>              提醒方式：system,sound,webhook,serverchan；none 为全部关闭
  --webhook-url <URL>             自定义 Webhook 地址
  --webhook-headers <JSON>        追加的请求头，JSON 字符串对象
  --webhook-body-template <JSON>  自定义 JSON 请求体模板
  --sound-file <PATH>             自定义 WAV 文件路径
  --serverchan-key <KEY>          Server酱 Max SendKey
```

可选项传 `none` 或空字符串可清除，例如：

```powershell
.\target\release\tarkov-status-monitor.exe config set --webhook-url none --webhook-headers none --webhook-body-template none
.\target\release\tarkov-status-monitor.exe config set --sound-file none --serverchan-key none
```

`config set --notify webhook` 但未配置 Webhook URL，或启用 `serverchan` 但找不到 SendKey 时，配置仍会保存并给出“尚未就绪”的提示；真正运行或发送测试通知前会报明确错误而不开始检查。

### 注册表值对照

| 值名 | 类型 | 默认 | 说明 |
| --- | --- | --- | --- |
| `IntervalSeconds` | `REG_DWORD` | `60` | 两次检查间隔，30–86400 秒（最小 30 秒用于保护官方接口） |
| `PauseOnExit` | `REG_DWORD` | `1` | 控制台完成后是否暂停：`1` 是、`0` 否 |
| `PausePrompt` | `REG_SZ` | `请按任意键继续. . .` | 控制台暂停提示文字 |
| `NotifyMethods` | `REG_SZ` | `system,sound` | 逗号分隔；空值表示不提醒 |
| `WebhookUrl` | `REG_SZ` | 无 | 自定义 Webhook 的 `http`/`https` 地址 |
| `WebhookHeaders` | `REG_SZ` | 无 | 追加请求头，JSON 字符串对象 |
| `WebhookBodyTemplate` | `REG_SZ` | 无 | 自定义 JSON 请求体模板；不存在时使用内置 JSON |
| `SoundFile` | `REG_SZ` | 无 | 自定义 WAV 文件；不存在时用系统提示音 |
| `ServerChanSendKey` | `REG_SZ` | 无 | Server酱 Max SendKey；环境变量 `SERVERCHAN_SENDKEY` 优先 |

程序运行时不生成配置文件或日志；`config reset` 会删除上述注册表项。`docs/main.png` / `docs/settings.png` 是文档截图资产，不是运行时数据。

> 密钥安全：`HKCU` 中的值是当前用户可读的明文，同一 Windows 账户下的进程也能读取。Server酱官方建议把 SendKey 放在环境变量中，本程序优先读取 `SERVERCHAN_SENDKEY`，并支持用注册表保存作为备选；命令行 `--serverchan-key`、GUI 密码框和注册表 `WebhookHeaders` 可能留下密钥痕迹，请按自己的安全要求选择。程序不会主动在 `config show`、错误信息或调试输出中打印 SendKey、Webhook 请求头值或带查询参数的完整 Webhook URL。

## 提醒方式

### 1. 系统通知

使用 Windows Toast 通知（WinRT），通过 PowerShell 的 AppUserModelID 发出，内容为“逃离塔科夫服务全部正常！”、完成时间和检查次数；测试通知则为测试标题和发送时间。

系统通知本身设为静默，因为“音效”是独立提醒方式；如果两者都启用，会收到一条 Toast 和一次提示音。Windows 的“专注助手”/“勿扰”/通知权限由系统控制，程序返回成功仅表示成功把 Toast 请求提交给系统。

### 2. 音效

- 默认播放 Windows `SystemAsterisk` 提示音。
- 可将 `SoundFile` 设为自定义 `.wav` 文件（仅支持 WAV）。
- 音效是同步播放的，即使关闭暂停，也会尽量把提示音播放完整后再退出；在 GUI 中它运行在自己的提醒线程，不阻塞窗口。
- 若启用了音效但自定义文件不存在，启动监控/测试通知之前就会报错。

```powershell
.\target\release\tarkov-status-monitor.exe config set --sound-file "C:\Windows\Media\notify.wav"
.\target\release\tarkov-status-monitor.exe test-notify --notify sound
```

### 3. 自定义 Webhook

启用并配置一个 HTTP(S) Webhook，每次测试/完成时 `POST` 一次；任意 `2xx` 视为成功，单次请求超时 15 秒。

```powershell
.\target\release\tarkov-status-monitor.exe config set `
  --webhook-url 'https://example.com/hook?token=替换为你的令牌' `
  --webhook-headers '{"Authorization":"Bearer 替换为你的令牌","X-Source":"tarkov-monitor"}' `
  --notify "system,sound,webhook"
```

`--webhook-headers` 会追加到请求头；`Content-Type` 默认是 `application/json`，可在请求头中覆盖。

#### 默认请求体

不设置 `WebhookBodyTemplate` 时发送：

```json
{
  "event": "services_normal",
  "title": "逃离塔科夫服务全部正常！",
  "message": "所有服务正常！\n完成时间：2026-12-27 01:00:38\n检查次数：1\n服务状态：9 项全部正常",
  "timestamp": "2026-12-27T01:00:38+08:00",
  "timestamp_local": "2026-12-27 01:00:38",
  "check_count": 1,
  "services": [
    { "name": "Website", "status": 0 }
  ]
}
```

测试通知的 `event` 为 `test`，`check_count` 为 `0`，`services` 为 `[]`。

#### 自定义请求体模板

需要兼容其他 Webhook 机器人格式时，用 `--webhook-body-template` 设置 JSON 模板。模板在每次发送前用单次扫描替换占位符，替换后必须是合法的 JSON（`config set` 和 GUI 保存时会先用测试通知校验一次）。

| 占位符 | 值 |
| --- | --- |
| `{{event}}` | `services_normal` 或 `test` |
| `{{title}}` | 通知标题 |
| `{{message}}` | 纯文本正文，含换行 |
| `{{timestamp}}` | 本地时间，`yyyy-MM-dd HH:mm:ss` |
| `{{timestamp_rfc3339}}` | 带时区的 RFC 3339 时间 |
| `{{check_count}}` | 检查次数（原始数字，测试通知为 `0`） |
| `{{services_json}}` | 服务列表 JSON 数组（原始 JSON） |

除 `{{check_count}}` 和 `{{services_json}}` 外，字符串占位符会按 **JSON 字符串内部内容** 转义（不含两侧引号）。因此模板里要给它们加双引号；`{{message}}` 的换行会变成 JSON 的 `\n` 转义。未知占位符或未闭合的 `{{` 会报错。

例如企业微信群机器人常用的文本消息格式：

```powershell
$template = '{"msgtype":"text","text":{"content":"{{title}}\n{{message}}\n{{timestamp}}"}}'
.\target\release\tarkov-status-monitor.exe config set `
  --webhook-url 'https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=替换为你的key' `
  --webhook-body-template $template `
  --notify "system,sound,webhook"
```

清除自定义模板、恢复内置 JSON：

```powershell
.\target\release\tarkov-status-monitor.exe config set --webhook-body-template none
```

Webhook 响应体只保留前 200 个字符用于错误显示；`Retry-After` 响应头若存在会显示在错误里。程序不会自动重试 Webhook（每次测试/完成提醒只尝试一次）。

### 4. Server酱 Max（SCMax）

按 [Server酱 Max 官方文档](https://doc.max.ft07.com/llms.txt) 和 [新版 `/v1/send` 接口文档](https://doc.max.ft07.com/api/send.md) 实现：

- SendKey 格式：`scx-<纯数字 uid>-<24 位字母或数字>`。
- 从 SendKey 自动提取 uid，请求 `POST https://<uid>.max.ft07.com/v1/send`，不写死根域名。
- 请求头 `Authorization: Bearer <SendKey>`，请求体是 `application/json`。
- 字段：`title`、`desp`（Markdown，含服务状态表）、`short`（通知栏摘要）、`tags`（`["逃离塔科夫","服务监控"]`）。
- HTTP `200` 视为受理成功，并显示返回的 `pushid`；其他状态显示 HTTP 状态、接口的 `code`/`error`/`message` 摘要以及 `Retry-After`（若有）。
- 不自动重试，避免在 429 时加剧限流；错误信息不会包含 SendKey。

#### 方式 A：环境变量（推荐）

```powershell
# 仅在当前 PowerShell 窗口有效；也可以写入 Windows 用户环境变量
$env:SERVERCHAN_SENDKEY = "scx-<uid>-<24位字母数字>"

.\target\release\tarkov-status-monitor.exe config set --notify "system,sound,serverchan"
.\target\release\tarkov-status-monitor.exe test-notify --notify serverchan
```

程序只读取 `SERVERCHAN_SENDKEY`，不会把环境变量中的值复制进注册表。环境变量非空时优先于 `ServerChanSendKey`。

#### 方式 B：注册表

```powershell
.\target\release\tarkov-status-monitor.exe config set `
  --serverchan-key "scx-<uid>-<24位字母数字>" `
  --notify "system,sound,serverchan"
.\target\release\tarkov-status-monitor.exe test-notify --notify serverchan
```

SendKey 会在保存时校验格式，非法时不会保存并报格式错误。GUI 中可在启用 Server酱 Max 后于密码框输入新 Key；留空保持不变，输入 `none` 清除。清除指令：`config set --serverchan-key none`。

## 测试提醒

CLI 的 `test-notify` 不请求状态接口、不影响注册表，会向当前启用的提醒方式同时发送一条测试通知：

```powershell
.\target\release\tarkov-status-monitor.exe test-notify
.\target\release\tarkov-status-monitor.exe test-notify --notify "system,sound,webhook,serverchan"
.\target\release\tarkov-status-monitor.exe test-notify --notify webhook
```

GUI 使用“设置”标签页底部的“发送测试提醒”按钮，效果相同（会先保存当前表单）；打开/保存设置本身不会发送通知。

任意提醒失败时 CLI 退出码为 `1`。`--notify none` 不会发送任何内容，仅提示当前未启用提醒方式。

## 开发与测试

```powershell
cd tarkov-status-monitor
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

当前 21 个单元测试覆盖：服务 JSON 解析与 HTTP 错误、全正常判断、检查间隔下限 30 秒校验、注册表读写/重置（使用唯一临时测试键并清理）、提醒方式解析、Webhook 默认请求体/自定义模板/自定义请求头、Server酱 Max 专属域名与鉴权请求、429 `Retry-After` 和错误脱敏、结果顺序以及多通道并行调度（双请求屏障服务器）。

已完成的界面验证：紧凑主窗口和“服务状态 / 设置 / 关于”三个标签页、服务状态页的 ✓/✕ 图标、设置表单直接内嵌在“设置”标签页（无第二个窗口）、同时启用系统通知+音效+Server酱三通道时表单完整显示、保存后注册表与主窗口摘要同步、系统通知+音效两通道同时测试提醒（2/2 成功，并行约 1.4 秒）、重新检查后的两通道完成提醒、输入框/开关/按钮 UI 自动化交互。“关于”页已实际打开查看：“保护官方网站”提示已移除，新增蓝色带下划线的开源地址；数据来源和开源地址两个链接在 UIA 树中均显示为 `Hyperlink`，点击回调调用 `cx.open_url` 交给默认浏览器；三张新截图（主界面、设置、关于）均带顶部“关于”标签。另已验证 `config set --interval 10` 被拒绝且不修改注册表。此前还验证过三通道（含本机模拟 Webhook）并发 3/3 成功和 Webhook 自定义请求头。图标已验证嵌入两个发布 EXE 且 256×256 帧与参考 EXE 像素一致。

调试时可用环境变量 `TARKOV_STATUS_API_URL` 临时覆盖状态接口地址（GUI 与控制台共用）；正常使用不要设置。

### 代码结构

| 文件 | 作用 |
| --- | --- |
| `src/lib.rs` | 核心库入口，供 GUI 和控制台两个二进制共用 |
| `src/main.rs` | 控制台程序入口、配置命令、测试通知命令 |
| `src/bin/tarkov-status-monitor-gui.rs` | GUI 子系统入口（不弹控制台窗口） |
| `src/gui/mod.rs` | GPUI 应用启动、主窗口选项、窗口图标加载、主题 |
| `src/gui/main_view.rs` | 紧凑主窗口：标签页切换、服务结果列表与 ✓/✕ 图标、摘要、异步检查与提醒调度 |
| `src/gui/settings_view.rs` | 内嵌在“设置”标签页的表单：检查间隔、通道开关、并行测试提醒与结果卡片 |
| `src/gui/shared.rs` | 通知提示、提醒结果模型等两个窗口共用的小类型 |
| `src/gui/theme.rs` | 简洁深色配色和字号 |
| `build.rs` | 通过 `winresource` 嵌入 Windows EXE 图标资源 |
| `resources/icon.ico` | 从参考 EXE 提取的同款图标（6 个尺寸） |
| `resources/icon.png` | 运行时窗口图标（256×256 的同一帧） |
| `src/settings.rs` | 设置模型、默认值、注册表读写与校验 |
| `src/status.rs` | 状态接口请求与响应解析 |
| `src/monitor.rs` | 控制台检查循环、彩色输出、异常/恢复/完成流程 |
| `src/notify/mod.rs` | 通知内容模型与多通道并行调度 |
| `src/notify/webhook.rs` | 自定义 Webhook、请求头、请求体模板 |
| `src/notify/serverchan.rs` | Server酱 Max 专属域名与推送请求 |
| `src/system_notify.rs` | Windows Toast 系统通知 |
| `src/sound.rs` | WinMM 音效与恢复短鸣 |
| `src/pause.rs` | 控制台“按任意键继续”等待逻辑 |
| `docs/main.png` | 新版紧凑主窗口实际截图 |
| `docs/settings.png` | 新版内嵌设置标签页实际截图（三通道启用状态） |
| `docs/about.png` | “关于”标签页实际截图 |

## 参考

- 原脚本：`1塔科夫更新.ps1`
- 逃离塔科夫服务状态接口：<https://status.escapefromtarkov.com/api/services>
- GPUI Kit 文档：<https://gpui-kit.com/docs/getting-started.md>
- 官方 GPUI 仓库：<https://github.com/zed-industries/gpui>
- Server酱 Max 文档入口：<https://doc.max.ft07.com/llms.txt>
- Server酱 Max 推送接口：<https://doc.max.ft07.com/api/send.md>
- Server酱 Max 专属域名：<https://doc.max.ft07.com/quickstart/push-domain.md>

## License

项目代码采用 [MIT License](LICENSE) 开源。

`resources/icon.ico` 和 `resources/icon.png` 是从需求指定的参考 EXE 中提取的同款图标素材，仅供按需求复用；其著作权归原权利人所有，不在 MIT License 的授权范围内。
