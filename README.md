# QuotaLeaf

一个 356 × 264 的 Windows 额度小窗。两份独立 Codex 登录和一份 CC Switch Antigravity Gemini 缓存，分别显示 5 小时、7 天剩余百分比与重置倒计时。

![示例数据，非真实账户](preview.png)

[下载 Windows x64 版](https://github.com/fengqiYangwhu/QuotaLeaf/releases/latest) · Windows 10 / 11，.NET Framework 4.8。未签名，亦可自行构建。

## 开始使用

1. 确认终端能运行官方 codex.exe，且支持 app-server。若系统只有 codex.cmd，请将官方 codex.exe 所在目录加入 PATH。
2. 打开 QuotaLeaf.exe，右键分别选择「登录 Codex 01」和「登录 Codex 02」，在官方页面选不同账号。两次登录请依次完成，程序不检查是否重复。账号顺序与 CC Switch 切换顺序无关。
3. 在 CC Switch 里刷新 Antigravity 的额度。组件只显示首个账号 Gemini 额度池，左侧时间表示缓存生成时间。CC Switch 不更新时这里也不会得到新值。
4. 拖动移动，右上角刷新，右键切换置顶或退出。每分钟重绘倒计时，每 5 分钟依次刷新。到期的旧数值隐藏，未知时间显示横线。

## 数据与资源

- 两个 CODEX_HOME 位于 %LOCALAPPDATA%\QuotaLeaf\codex1 和 codex2。登录凭据由官方 CLI 管理，切勿分享这些目录。组件调用临时 codex app-server 的 account/rateLimits/read，查询后退出，不访问 CC Switch 的 Codex 凭据。退出组件不会注销账号。
- 读取 %USERPROFILE%\.cc-switch\agy_accounts.json 时整个文件进入进程内存，仅读取 last_quota 展示，不复制文件、不上传。CC Switch 文件格式变化可能导致缓存不可读。
- 程序只保存窗口位置。无 WebView、遥测或自启动。登录和刷新时官方 CLI 会连接服务，产生额外的瞬时资源开销。
- 开发机一次 15 秒示例窗口测试约 35.6 MiB 工作集、63 ms CPU 时间。此短测不包含真实账号联网刷新，不能代表长期或峰值。已验证真实缓存解析、模拟 Codex 额度和未登录接口响应，尚未验证双账号在线刷新。

## 构建

在 Windows 下运行 build.cmd，输出 bin\QuotaLeaf.exe。运行 bin\QuotaLeaf.exe --check 可生成合成数据预览并执行约 15 秒检查，结果在 bin\check.txt。请在项目根目录运行。此检查会读取本机缓存是否可用，预览不含用户数据。

设计参考 [Margin](https://github.com/Abulkosim/margin) 的多账户紧凑视图、[usage](https://github.com/aqua5230/usage) 的额度窗口划分和 [CC Switch](https://github.com/farion1231/cc-switch) 的本地数据结构。独立 C# 实现，不附带上述软件。
