# QuotaLeaf

Windows 10/11 x64 托盘额度小窗 · Rust + Win32 · MIT

[下载 v0.5.0 试用版](https://github.com/fengqiYangwhu/QuotaLeaf/releases/download/v0.5.0/QuotaLeaf.exe) · [版本记录](https://github.com/fengqiYangwhu/QuotaLeaf/releases)

<img src="preview/tray.png" width="394" alt="浅色托盘弹窗，使用合成示例数据">

圆环和数字表示**剩余比例**，下方是距离重置的时间。红色表示剩余不足 10%。横线表示没有可用数据。过期的读数显示「待刷新」，不会直接假设额度恢复到 100%。跟随 Windows 应用深浅色。

## 开始使用

1. 退出旧版，运行未签名的单文件 EXE。若 Windows 将图标收进「显示隐藏的图标」，可把双色圆环拖到时钟旁。悬停展开，移入面板可继续查看，移开约半秒收起。单击托盘图标固定，再单击关闭。超过六行时滚轮翻页，也能点击左下角翻页。
2. 首次启动会自动检测本机已登录的客户端。找到账号后进入账号管理，没有找到则直接进入添加页。以后每次启动和刷新都会检测。托盘右键可选「重新检测本机登录」。
3. 在「账号管理 → 添加账号」选择服务，按官方登录页面或客户端提示操作。完成授权后自动核验并刷新账号列表。缺少客户端时，点「安装指引」打开官方页面，安装后重新检测。如果安装程序修改了 PATH，可能需要重启组件。
4. 移除账号后，自动检测不会将该来源加回来。可在「已移除」中恢复监控。已有别名和排序会保留。默认每 5 分钟刷新。

<img src="preview/add.png" width="508" alt="添加账号，展示模拟的客户端安装情况">

### 登录方式

| 服务 | 自动识别与手动登录 | 注意事项 |
|---|---|---|
| Codex | 识别当前 ChatGPT 文件登录和组件内的独立账号。点击卡片打开 Codex 官方登录，另可导入 auth.json | 按账号 ID 去重。需要 Codex CLI，通过 app-server 查询 |
| Antigravity | agy login --status 确认登录，agy usage --json 获取额度。点击后运行 agy login | 首个位置使用本机登录，后续使用独立目录，最多 10 个。不同 CLI 版本可能共享系统登录 |
| Claude Code | 识别 Claude.ai 订阅登录。添加账号使用单独的 CLAUDE_CONFIG_DIR，行内「重新登录」在该行对应的客户端配置中操作 | 授权过期时保留可识别的账号并显示提示。额度读取依赖 usage 权限 |
| Gemini CLI | 检测当前 Google 登录。点击后打开 Gemini CLI，按提示登录或输入 /auth | 可能需要配置 GOOGLE_CLOUD_PROJECT。切换登录将改变当前 CLI 账号 |
| Copilot | 通过 GitHub CLI 的网页登录和 Copilot 接口核验 | 仅登录 GitHub 不保证有 Copilot 权限。登录会影响 gh 的当前账号 |
| Cursor | 通过 Cursor Agent CLI 登录和检测状态 | 仅识别 CLI 登录，额度需要单独配置高级来源 |

组件不读取浏览器 Cookie 库，不接收网站密码。仅在网页上登录、只登录了桌面 IDE 或使用了非标准客户端时，可能无法识别。识别到登录也可能没有可读的额度，面板会保留状态并用横线表示缺失读数。不会把缺失数据当成 0%。

右键「高级配置文件」可打开 %LOCALAPPDATA%\\QuotaLeaf\\accounts.json。codex 是扫描的独立账号位置上限（0–20），不包含当前本机登录。antigravity 控制是否查询 agy。已有手动高级来源时，会跳过同服务的默认本机来源。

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
- 新发现的本机 Codex 直接使用官方登录。检测时不复制刷新令牌。第一次主动切走时，若该账号还没有独立位置，组件会保留仅含访问授权的临时账号，方便继续监控。建议点击「独立登录」授权同一账号以支持续期。
- 「切换」先查询目标账号验证可用性，然后保存 Windows DPAPI 加密备份、核对当前登录、替换本地 auth.json 并回读验证。只写目标访问数据，刷新令牌留在组件的独立目录。若无法识别本地 ChatGPT 登录则不提供切换。切换影响本地新请求，正在运行的 Codex 实例可能需要重新打开，不会强制重启。可通过托盘菜单恢复之前备份的完整登录。
- QuotaLeaf 不读写 CC Switch，也不与其他切号器同步选中项。请避免同时用多个工具切换同一份登录。仅有访问令牌的旧账号到期后须更新。「临时授权 · 独立登录」可为原账号重新授权，或者导入同一账号独占的有效登录文件。不要让两个程序共用同一个轮换中的刷新令牌。

## 高级来源（可选）

默认配置见 [accounts.example.json](accounts.example.json)。按需将对应行 enabled 改为 true。复制一行并更改 label、在 token_env 名称末尾追加 _2 等后缀即可区分多个账号。最多启用 40 个额外条目。

优先用右键菜单打开 Windows 凭据管理器，在 Windows 凭据中添加普通凭据。地址填下表对应名称，用户名可填本地别名，密码字段放你有权使用的对应服务凭据。也可在启动进程前提供同名环境变量。**不要把令牌写进 JSON、聊天或 GitHub**。不愿交给第三方程序读取凭据时，使用下面的离线模式。

| provider | 凭据名称 | 所需数据 | 展示 |
|---|---|---|---|
| Claude Code | QUOTALEAF_CLAUDE | 有 usage 权限的 OAuth access token | 5 小时、7 天 |
| Gemini CLI | QUOTALEAF_GEMINI | Google OAuth access token，另填 project 项目 ID | Pro、Flash 各取返回的最低剩余比例 |
| Copilot | QUOTALEAF_COPILOT | 有权调用 Copilot 用量接口的 GitHub OAuth token | 高级请求、聊天 |
| Cursor | QUOTALEAF_CURSOR | WorkosCursorSessionToken 的值 | 套餐、Auto |

四个适配器使用固定 HTTPS 域名，禁用重定向，不读取浏览器 Cookie 库，不自动续期。部分接口未公开或仅适用于特定方案，令牌过期或响应格式变化可能导致无数据。四项用量解析以模拟数据测试。QuotaLeaf 是独立开源项目。

离线模式可在该账号的 JSON 对象添加 snapshot 字段，例如 "snapshot":"copilot.json"。把该服务用量接口返回的原始 JSON 放在本地设置目录，组件将只读这个文件而不联网。快照须自行更新。底部检查时间仅说明程序何时读取数据。

## 隐私与性能

- 登录配置位于 %LOCALAPPDATA%\\QuotaLeaf。Codex 的标准 auth.json 包含敏感数据，请保护账号目录，不要上传。组件不会上传统计数据或调用切号器。核对模型使用 Windows 自带 SQLite 只读查询模型字段，不读取消息正文。
- v0.5.0 已在隔离环境用模拟登录测试初次检测、添加、取消、重复账号、移除和切换。真实环境验证了 Codex 和 Antigravity 额度读取、Claude Code 登录状态。没有使用真实账号逐家执行网页登录和切号。Windows 客户端路径和不同服务的登录能力可能随版本变更。
- Windows 下安装稳定版 Rust，运行 build.cmd 或 cargo build --release --locked。测试用 cargo test --release --locked。添加 --demo 可查看示例面板。旧版 C# 源码仅供查阅，不参与 Rust 构建。

交互参考 [CodexBar](https://github.com/steipete/CodexBar)、[Cockpit Tools](https://github.com/jlcodes99/cockpit-tools)、[CC Switch](https://github.com/farion1231/cc-switch)。仅在用户操作时切换本地账号，不做自动路由。
