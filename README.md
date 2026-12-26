# 逃离塔科夫 更新状态监控

一个简单的 Windows 桌面小工具：查看《逃离塔科夫》官网各项服务状态，全部正常时通过多个通道同时提醒。

<table>
<tr>
<td><img src="docs/main.png" width="320" alt="服务状态界面"></td>
<td><img src="docs/settings.png" width="320" alt="设置界面"></td>
</tr>
<tr>
<td align="center">服务状态</td>
<td align="center">设置</td>
</tr>
</table>

## 下载

前往 [Releases](https://github.com/lxgz12345/tarkov-status-monitor/releases/latest) 下载最新版：

| 版本 | 下载 |
| --- | --- |
| **图形界面版（推荐）** | [tarkov-status-monitor-gui.exe](https://github.com/lxgz12345/tarkov-status-monitor/releases/latest/download/tarkov-status-monitor-gui.exe) |
| 控制台版（可选） | [tarkov-status-monitor.exe](https://github.com/lxgz12345/tarkov-status-monitor/releases/latest/download/tarkov-status-monitor.exe) |
| 完整压缩包（两个版本 + 说明） | [tarkov-status-monitor-windows-x64.zip](https://github.com/lxgz12345/tarkov-status-monitor/releases/latest/download/tarkov-status-monitor-windows-x64.zip) |

适用于 Windows 10/11 x64，无需安装，双击运行。Release 中的可执行文件由 SignPath 签名；如仍遇到 SmartScreen 提示，可选择“更多信息 → 仍要运行”。

## 功能

- 监控官网九项服务状态：正常显示绿色 ✓，异常显示红色 ✕，并可查看检查时间、次数和下次检查倒计时。
- 全部服务正常时显示完成时间并发送完成提醒；存在异常或网络失败时自动继续检查，不会误报完成。
- 四种提醒方式可任意多选并**同时发送**：Windows 系统通知、音效、自定义 Webhook、Server酱 Max。
- 支持自定义 WAV 音效、Webhook 请求头与 JSON 模板；Server酱 Max 支持环境变量或注册表保存 SendKey。
- 检查间隔 30–86400 秒（默认 60 秒）。配置只保存在当前用户注册表，不产生配置文件或日志。
- 打开界面即自动检查；完成后不会退出，可重新检查，也可以直接关闭窗口。

## 使用

1. 双击 `tarkov-status-monitor-gui.exe`。
2. 程序会自动请求官方状态接口，主窗口显示各服务状态；全部正常或存在异常时，底部会显示对应摘要和下一步操作。
3. 在「设置」里调整检查间隔与提醒方式，在「关于」里查看制作信息、数据来源和开源地址。

## 配置

所有设置都在同一个窗口的「设置」标签页内完成，修改后点「保存设置」即可；「发送测试提醒」会先保存再立即测试所有已启用的提醒通道。

| 项目 | 说明 |
| --- | --- |
| 检查间隔 | 30–86400 秒，默认 60 秒；建议不要设置得过短 |
| 系统通知 | Windows Toast，静默显示 |
| 音效 | 默认使用系统提示音；可填写自定义 WAV 路径 |
| 自定义 Webhook | 填写 URL 后启用；可选附加请求头（JSON 对象）和请求体模板（JSON） |
| Server酱 Max | 启用后可在密码框填写 SendKey；留空保持原值，输入 `none` 清除。环境变量 `SERVERCHAN_SENDKEY` 优先 |

说明：

- 测试提醒会显示每个通道的成功/失败结果和并行耗时；某个通道失败不影响其他通道。
- 若修改设置时监控正在运行，当前这一轮仍使用启动时的配置；点「停止」或等这一轮结束，再点「重新检查」即可应用新配置。
- 配置保存在 `HKCU\Software\TarkovStatusMonitor`。ServerChan SendKey 和 Webhook 请求头/URL 可能包含敏感信息，注册表中的值对当前 Windows 用户明文可读，请勿将自己的密钥提交到仓库。
- 检查间隔最小 30 秒、默认 60 秒，避免对官方接口造成不必要压力。

### 自定义 Webhook

启用后会向指定 URL 发送 HTTP `POST` 请求，任意 `2xx` 状态码视为成功，单次超时 15 秒。可在 GUI 中填写 URL、附加请求头和请求体模板；也可以在控制台使用 `config set` 配置（见下方控制台版）。

<details>
<summary>默认请求体与自定义模板（点击展开）</summary>

默认请求体：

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

自定义模板必须是替换后仍然合法的 JSON。字符串占位符会按 JSON 字符串内部内容转义（不含两侧引号），因此请放在双引号中：

| 占位符 | 值 |
| --- | --- |
| `{{event}}` | `services_normal` 或 `test` |
| `{{title}}` | 通知标题 |
| `{{message}}` | 纯文本正文，含换行 |
| `{{timestamp}}` | 本地时间 `yyyy-MM-dd HH:mm:ss` |
| `{{timestamp_rfc3339}}` | 带时区的 RFC 3339 时间 |
| `{{check_count}}` | 检查次数（原始数字，测试通知为 `0`） |
| `{{services_json}}` | 服务列表 JSON 数组（原始 JSON） |

例如企业微信群机器人文本消息格式：

```json
{"msgtype":"text","text":{"content":"{{title}}\n{{message}}\n{{timestamp}}"}}
```

未知占位符或未闭合的 `{{` 会报错。默认请求体不含模板时直接使用内置 JSON。Webhook 响应体只显示前 200 个字符，`Retry-After` 会包含在错误信息中；不会自动重试。
</details>

### Server酱 Max

- SendKey 格式：`scx-<纯数字 uid>-<24 位字母或数字>`。
- 程序自动从 SendKey 提取 uid，向 `https://<uid>.max.ft07.com/v1/send` 发送 `POST` 请求，`Authorization: Bearer <SendKey>`。
- 请求体包含 `title`、`desp`（Markdown 状态表）、`short`（通知栏摘要）、`tags`。
- HTTP `200` 表示受理成功；其他状态会显示状态码、接口错误摘要和 `Retry-After`（若有）。
- 环境变量 `SERVERCHAN_SENDKEY` 优先于注册表中保存的 Key；GUI 的 SendKey 输入框是密码框，不回显已保存的 Key。
- 接口细节参考 [Server酱 Max 文档](https://doc.max.ft07.com/llms.txt) 和 [新版 `/v1/send` 接口](https://doc.max.ft07.com/api/send.md)。

## 关于

「关于」页说明：

- 本软件由 **DeepSeek-V4.1-Flash-1214** 制作。
- 数据来源：[https://status.escapefromtarkov.com](https://status.escapefromtarkov.com)（蓝色可点击链接）。
- 官网状态更新有延迟（数分钟到数小时不等），因此本软件通常用于正在玩其他游戏、不方便登录游戏时查看服务状态。
- 开源地址：[https://github.com/lxgz12345/tarkov-status-monitor](https://github.com/lxgz12345/tarkov-status-monitor)（蓝色可点击链接）。

## 控制台版（可选）

控制台版为 `tarkov-status-monitor.exe`，适合脚本或习惯命令行的用户；图形界面版不需要使用它。两者共用注册表配置。

不带参数运行即可启动控制台监控：

```powershell
.\tarkov-status-monitor.exe
```

控制台版全部正常后会显示“所有服务正常！”和时间，并默认显示 `请按任意键继续. . .` 等待按键后退出；存在异常时每轮等待设定间隔后继续检查。常用命令：

```powershell
# 控制台监控；本次不暂停且不发送完成提醒
.\tarkov-status-monitor.exe run --no-pause --notify none

# 本次只用系统通知和音效（覆盖注册表，不写回）
.\tarkov-status-monitor.exe run --notify "system,sound"

# 向当前启用的提醒通道发送测试通知
.\tarkov-status-monitor.exe test-notify

# 查看 / 修改 / 重置注册表配置
.\tarkov-status-monitor.exe config show
.\tarkov-status-monitor.exe config set --interval 60 --notify "system,sound,serverchan"
.\tarkov-status-monitor.exe config reset
```

`--notify` 可选：`system`、`sound`、`webhook`、`serverchan`，多个用逗号分隔，`none` 表示全部关闭。`run --pause` 可强制暂停；`config set --pause on|off` 设置控制台完成后是否暂停。

### 控制台配置项

`config set` 支持：

```text
--interval <SECONDS>            检查间隔，30–86400 秒，默认 60
--pause <on|off>                控制台模式完成后是否暂停
--prompt <TEXT>                 控制台暂停提示文字
--notify <METHODS>              提醒方式：system,sound,webhook,serverchan 或 none
--webhook-url <URL>             Webhook 地址
--webhook-headers <JSON>        附加请求头，JSON 字符串对象
--webhook-body-template <JSON>  Webhook 请求体模板
--sound-file <PATH>             自定义 WAV 文件
--serverchan-key <KEY>          Server酱 Max SendKey
```

可选项传 `none` 可清除；`config show` 会隐藏密钥、请求头值和 Webhook URL 的路径/查询参数。

<details>
<summary>注册表值对照（点击展开）</summary>

| 值名 | 类型 | 默认 | 说明 |
| --- | --- | --- | --- |
| `IntervalSeconds` | `REG_DWORD` | `60` | 检查间隔，30–86400 秒 |
| `PauseOnExit` | `REG_DWORD` | `1` | 控制台完成后是否暂停：`1` 是、`0` 否 |
| `PausePrompt` | `REG_SZ` | `请按任意键继续. . .` | 控制台暂停提示文字 |
| `NotifyMethods` | `REG_SZ` | `system,sound` | 逗号分隔；空值表示不提醒 |
| `WebhookUrl` | `REG_SZ` | 无 | Webhook 地址（http/https） |
| `WebhookHeaders` | `REG_SZ` | 无 | 附加请求头，JSON 字符串对象 |
| `WebhookBodyTemplate` | `REG_SZ` | 无 | 自定义 JSON 请求体模板 |
| `SoundFile` | `REG_SZ` | 无 | 自定义 WAV 文件；留空用系统提示音 |
| `ServerChanSendKey` | `REG_SZ` | 无 | Server酱 Max SendKey，环境变量优先 |

</details>

## 从源码构建

需要 Windows 10/11、MSVC Rust 工具链（本机 `rustc 1.101.0`）。界面使用 GPUI Kit `1.1.0`（内部使用官方 `gpui 0.3.0`）。

```powershell
git clone https://github.com/lxgz12345/tarkov-status-monitor.git
cd tarkov-status-monitor
cargo build --release
```

生成 `target\release\tarkov-status-monitor-gui.exe` 和 `target\release\tarkov-status-monitor.exe`。`cargo run --release` 默认启动 GUI；`cargo test` 运行单元测试（当前 21 项）。如果 crates.io 网络需要代理，请按本机环境设置 `HTTP_PROXY` / `HTTPS_PROXY`。

推送 `v*` 标签（如 `v1.0.0`）时，GitHub Actions 会自动在 Windows runner 上构建、测试，并通过 SignPath 完成代码签名，然后发布 GitHub Release。也可以在 Actions 页面手动运行 **Build and sign release** 工作流并填写已有标签名。仓库需要在 `SignPath` 环境中配置 `SIGNPATH_API_TOKEN` secret 和 `SIGNPATH_ORGANIZATION_ID`、`SIGNPATH_PROJECT_SLUG`、`SIGNPATH_SIGNING_POLICY_SLUG` 变量。

## 许可

项目代码采用 [MIT License](LICENSE) 开源。`resources/icon.*` 为需求指定的第三方图标素材，不在 MIT 授权范围内。其余第三方依赖遵循各自的开源许可。
