# QuotaLeaf 前端

使用 React 19、TypeScript、Lucide 图标和 SVG 绘制。用现代 Edge 或 Chrome 打开 `dist/QuotaLeaf.html`，无需本地服务器。文件使用内嵌脚本和样式，内容安全策略禁止网络请求。

## 本地构建

使用 Node.js 24。在 frontend 目录运行以下命令。

```sh
npm ci
npm test
npm run build
```

`dist/Native.html` 由 Rust 在构建时嵌入 exe。直接用浏览器打开只会显示启动提示。另一份 `dist/QuotaLeaf.html` 用于离线交互预览。在本机有 Playwright 与 Chromium 时，可执行 `npm run test:ui` 验证 WebView2 消息、长列表、弹窗、隐私及计时器行为。可用环境变量 `PLAYWRIGHT_MODULE` 指定 Playwright 包路径，用 `CHROME_PATH` 指定浏览器。

## 体验方式

- 点击面板标题旁的眼睛或按 Ctrl+Shift+H 可切换隐私模式。F5 刷新全部账号。在面板里按 Tab 可聚焦额度读数并查看精确重置时间，Esc 先收起提示。编辑别名和打开其他弹窗时不响应面板快捷键。
- 初次打开默认居中展示「当前账号优先」。点标题栏的布局按钮切换「轻盈列表」。悬停数字查看精确重置时间，点击百分比或圆环单独刷新。
- 「设置 → 常规」可分别选择悬停或点击显示、Mini 或完整面板。悬停延迟可选 200、400、600 或 800 毫秒，默认 400 毫秒，快速移开取消。点击模式下单击打开，点击外部收起，图钉可固定。重置时间可切换倒计时或具体时刻，默认两种面板都显示倒计时。Mini 底部显示下次自动刷新倒计时，悬停账号行可看单独的刷新计划。悬停备用 Codex 可模拟切号。
- 「设置 → 任务栏」可为 Antigravity 账号在 Mini、任务栏小组件上分别指定模型池。自动避让图标和「高级」中的极致省资源模式由 Windows 宿主执行，离线预览仅演示开关状态。
- 账号管理支持调整顺序、修改别名、切换 Codex、移除和恢复。点击账号检查模拟授权状态或设置独立刷新间隔。添加流程提供六种服务，其中 Codex 可模拟导入 auth.json。
- 顶部网络按钮可切换模拟断网。刷新成功会消耗 1 个百分点，窗口到期后需再次刷新。低额度会加快刷新。托盘应用图标只显示当前 Codex，小组件按勾选账号显示。
- 外观、别名和账号变更保存在浏览器本地存储的 QuotaLeaf.demo.react.1。点击顶部复位图标还原示例。请勿录入任何真实凭据。

## 接入边界

`main.tsx`、`preview.tsx` 和 `Mini.tsx` 仅用于离线演示。Windows 上的 Mini 面板由 Rust 的 `src/mini.rs` 直接绘制，触发策略在 `src/hover.rs`。完整面板和设置的生产入口 `native.tsx` 通过 WebView2 消息获取 Rust 状态，使用 `controller.ts` 与演示版共用 React 视图。生产入口不存储账号或模拟授权，额外模型池和每个时间窗口的缓存状态独立显示。

Rust 侧 `webhost.rs` 管理控制器和导航限制，`webwindow.rs` 负责托盘定位、缩放、隐藏与回收，`webbridge.rs` 映射界面数据并校验命令。新页面先发 ready，收到 state 后报告尺寸。只有当前 revision 的尺寸和弹窗状态才会生效。

## 视觉与可用性

参考 Apple Human Interface Guidelines 中的 [侧栏](https://developer.apple.com/design/human-interface-guidelines/sidebars)、[表单弹窗](https://developer.apple.com/design/human-interface-guidelines/sheets) 和 [开关](https://developer.apple.com/design/human-interface-guidelines/toggles)。提供浅色和深色外观、键盘焦点、Esc 关闭、减少动画和透明度的媒体查询。代表性静态色对按 WCAG 相对亮度公式计算，浅色正文与辅助文字在 #E6EFFB 上为 13.78 和 5.17，深色在 #293344 上为 11.64 和 6.75。透明层实际对比度会受背景影响。
