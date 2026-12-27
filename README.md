# QuotaLeaf

Windows 10/11 x64 托盘额度小窗 · Rust + Win32 · MIT

[下载 v0.4.0 试用版](https://github.com/fengqiYangwhu/QuotaLeaf/releases/download/v0.4.0/QuotaLeaf.exe) · [版本记录](https://github.com/fengqiYangwhu/QuotaLeaf/releases)

<img src="preview/tray.png" width="394" alt="浅色托盘弹窗，使用合成示例数据">

圆环和数字表示**剩余比例**，下方是距离重置的时间。红色表示剩余不足 10%。横线表示没有可用数据。过期的读数显示「待刷新」，不会直接假设额度恢复到 100%。跟随 Windows 应用深浅色。

## 开始使用

1. 退出旧版，运行未签名的单文件 EXE。若 Windows 将图标收进「显示隐藏的图标」，可把双色圆环拖到时钟旁。悬停展开，移入面板可继续查看，移开约半秒收起。单击托盘图标固定，再单击关闭。超过六行时滚轮翻页，也能点击左下角翻页。
2. **Codex** 使用官方 codex.exe 的 app-server。先确认 where.exe codex.exe 能找到它。右键选择「添加 Codex · 官方登录」或「导入或更新 auth.json」。初始两个位置可以分别登录。通过官方 CLI 独立登录后，续期由对应目录的 Codex CLI 处理。取消登录或所选账号不匹配时保留旧授权。
3. **Antigravity** 通过官方 agy.exe usage --json 直接读取 Gemini 和有有效窗口的第三方模型池。默认查找 %USERPROFILE%\\.gemini\\bin\\agy.exe 或 PATH。第一个配置使用系统 agy 登录，右键可打开 agy login。额外配置可设置 agy_profiles（1–10），用独立的用户目录启动 CLI，属于实验功能。若 CLI 版本共享系统登录，请核实账号是否重复。
4. 右键「高级配置文件」打开 %LOCALAPPDATA%\\QuotaLeaf\\accounts.json。保存后在托盘菜单刷新。codex 为账号数量（0–20），antigravity 控制是否调用 agy。默认每五分钟刷新。未启用的可选服务不请求网络。

## 设置与账号管理

<img src="preview/settings.png" width="48%" alt="常规设置"> <img src="preview/accounts.png" width="48%" alt="账号管理">

点击面板右下角「设置」，或右键托盘图标选择「设置与账号管理」。

- **常规** 选择每 1、5、15、30 或 60 分钟刷新。托盘圆环默认指示当前 Codex 的 5 小时剩余额度，可改成 7 天或静态图标。无法匹配当前账号或读数过期时使用静态图标。
- **通知** 每个账号的每个额度窗口首次低于 10% 时提醒一次。到达重置时间后，等下次读取确认新窗口和可用额度再通知。查询失败不会被视为重置。两个通知开关独立，显示效果受 Windows 通知设置和勿扰模式影响。
- **开机自动启动** 默认关闭。开启时仅为当前 Windows 用户登记此 EXE 的路径，在登录后启动。移动文件前先关闭此项，再从新路径打开并启用。
- **账号管理** 可添加账号、导入登录文件、重新授权、编辑别名和上下调整顺序。移除只停止监控，可从「已移除」恢复。移除非当前 Codex 时另有可选开关，可删除组件内的独立登录文件。删除后须重新授权。排序不会变更账号目录或登录身份。
- **本地偏好** preferences.json 记录显示顺序、移除项和常规设置。alerts.json 记录上次额度与通知状态，以便重启后去重。请勿共享这些文件。

## 备注和切换

<img src="preview/alias.png" width="398" alt="编辑账号别名">

- 点击名称或铅笔设置别名，Enter 保存，Esc 取消，清空恢复默认。Codex 的备注绑定账号 ID，Antigravity 绑定 CLI 配置位置，可选服务绑定配置来源。备注仅保存在本机 aliases.json。
- 「当前」匹配 CODEX_HOME（默认为 %USERPROFILE%\\.codex）的 auth.json。标题下显示最近更新的未归档用户会话模型，找不到时回退到配置的默认模型。多会话时不一定是前台窗口正在使用的模型。
- 「切换」先查询目标账号验证可用性，然后保存 Windows DPAPI 加密备份、核对当前登录、替换本地 auth.json 并回读验证。只写目标访问数据，刷新令牌留在组件的独立目录。若无法识别本地 ChatGPT 登录则不提供切换。切换影响本地新请求，正在运行的 Codex 实例可能需要重新打开，不会强制重启。可通过托盘菜单恢复之前备份的完整登录。
- QuotaLeaf 不读写 CC Switch，也不与其他切号器同步选中项。请避免同时用多个工具切换同一份登录。仅有访问令牌的旧账号到期后须更新。「临时授权 · 独立登录」可为原账号重新授权，或者导入同一账号独占的有效登录文件。不要让两个程序共用同一个轮换中的刷新令牌。

## 额外账号（实验性）

默认配置见 [accounts.example.json](accounts.example.json)。按需将对应行 enabled 改为 true。复制一行并更改 label、在 token_env 名称末尾追加 _2 等后缀即可区分多个账号。最多启用 40 个额外条目。

优先用右键菜单打开 Windows 凭据管理器，在 Windows 凭据中添加普通凭据。地址填下表对应名称，用户名可填本地别名，密码字段放你有权使用的对应服务凭据。也可在启动进程前提供同名环境变量。**不要把令牌写进 JSON、聊天或 GitHub**。不愿交给第三方程序读取凭据时，使用下面的离线模式。

| provider | 凭据名称 | 所需数据 | 展示 |
|---|---|---|---|
| Claude Code | QUOTALEAF_CLAUDE | 有 usage 权限的 OAuth access token | 5 小时、7 天 |
| Gemini CLI | QUOTALEAF_GEMINI | Google OAuth access token，另填 project 项目 ID | Pro、Flash 各取返回的最低剩余比例 |
| Copilot | QUOTALEAF_COPILOT | 有权调用 Copilot 用量接口的 GitHub OAuth token | 高级请求、聊天 |
| Cursor | QUOTALEAF_CURSOR | WorkosCursorSessionToken 的值 | 套餐、Auto |

四个适配器使用固定 HTTPS 域名，禁用重定向，不读取浏览器 Cookie 库，不自动续期。部分接口未公开或仅适用于特定方案，令牌过期或响应格式变化可能导致无数据。它们已通过本地样例解析测试，**尚无真实账号端到端验证**。不是上述服务的官方应用。

离线模式可在该账号的 JSON 对象添加 snapshot 字段，例如 "snapshot":"copilot.json"。把该服务用量接口返回的原始 JSON 放在本地设置目录，组件将只读这个文件而不联网。快照须自行更新。底部检查时间仅说明程序何时读取数据。

## 隐私与性能

- 登录配置位于 %LOCALAPPDATA%\\QuotaLeaf。Codex 的标准 auth.json 包含敏感数据，请保护账号目录，不要上传。组件不会上传统计数据或调用切号器。核对模型使用 Windows 自带 SQLite 只读查询模型字段，不读取消息正文。
- v0.4.0 已用模拟数据测试切换、冲突保护、备份恢复、别名持久化、账号排序和通知去重。通过双 Codex 及单 Antigravity CLI 本地读取验证。未用真实账户执行切换或令牌到期测试。
- Windows 下安装稳定版 Rust，运行 build.cmd 或 cargo build --release --locked。测试用 cargo test --release --locked。添加 --demo 可查看示例面板。旧版 C# 源码仅供查阅，不参与 Rust 构建。

交互参考 [CodexBar](https://github.com/steipete/CodexBar)、[Cockpit Tools](https://github.com/jlcodes99/cockpit-tools)、[CC Switch](https://github.com/farion1231/cc-switch)。仅在用户操作时切换本地账号，不做自动路由。
