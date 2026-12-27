# QuotaLeaf

Windows 10/11 x64 托盘额度小窗 · Rust + Win32 · MIT

[下载 v0.2.0 试用版](https://github.com/fengqiYangwhu/QuotaLeaf/releases/download/v0.2.0/QuotaLeaf.exe) · [版本记录](https://github.com/fengqiYangwhu/QuotaLeaf/releases)

<img src="tray-v02.png" width="362" alt="浅色托盘弹窗，使用合成示例数据">

圆环和数字表示**剩余比例**，下方是距离重置的时间。红色表示剩余不足 15%。横线表示没有可用数据。过期的读数显示「待刷新」，不会直接假设额度恢复到 100%。跟随 Windows 应用深浅色。

## 开始使用

1. 退出旧版，运行未签名的单文件 EXE。若 Windows 将图标收进「显示隐藏的图标」，可把双色圆环拖到时钟旁。悬停展开，移入面板可继续查看，移开约半秒收起。单击托盘图标固定，再单击关闭。超过六行时滚轮翻页，也能点击左下角翻页。
2. **Codex** 需要官方 codex.exe 在 PATH 中，支持 app-server。右键图标依次登录 01、02，在官方页面选择不同账号。登录目录沿用 v0.1 的 %LOCALAPPDATA%\QuotaLeaf\codex1、codex2，和 CC Switch 的切号状态独立。程序不检查重复登录。若首次使用，请先确认命令行能运行 where.exe codex.exe。
3. **Antigravity** 在 CC Switch 刷新各账号后读取本地缓存。每号显示 Gemini，有有效重置时间时另列第三方模型池。按缓存顺序编号，顺序可能变化。标签显示缓存年龄。组件刷新不会强制 CC Switch 请求新数据。
4. 右键「编辑账号设置」打开 %LOCALAPPDATA%\QuotaLeaf\accounts.json。手动保存后在托盘菜单刷新。codex 为账号数量（0–20），antigravity 控制本地缓存读取。每五分钟自动刷新。未启用的可选服务不请求网络。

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

- 不上传统计数据，不开本地监听端口。Codex 使用官方子进程读取 account/rateLimits/read，结束即退出。CC Switch 的 .cc-switch/agy_accounts.json 会整体读入进程内存，仅展示 last_quota，不复制凭据。请勿分享应用数据目录。
- v0.2.0 开发机 EXE 459 KiB。启动并收起，默认配置、Codex 未登录、读取本机 Antigravity 缓存时，15 秒样本工作集约 7.1 MiB，私有内存 1.47 MiB，系统报告 CPU 时间增量 0 ms。非长期保证，不含联网、CLI 子进程和弹窗绘制峰值。
- Windows 下安装稳定版 Rust，运行 build.cmd 或 cargo build --release --locked。测试用 cargo test --release --locked。添加 --demo 可查看示例面板。旧版 C# 源码仅供查阅，不参与 Rust 构建。

交互参考 [CodexBar](https://github.com/steipete/CodexBar)、[Cockpit Tools](https://github.com/jlcodes99/cockpit-tools)、[CC Switch](https://github.com/farion1231/cc-switch)。本项目聚焦额度查看，不提供账号路由或自动切号。
