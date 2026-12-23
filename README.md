# DroidSimDesk

安卓模拟桌面：基于 droidsim / android apksim 的轻量桌面控制台。
Tauri v2 + Rust core + React/TypeScript。core 不依赖 Tauri，后续可拆 daemon 或迁移 GUI 框架。

droidsim 是 Google Android CLI 里隐藏的 apksim（`ANDROID_CLI_APKSIM=1 android apksim`）：
单应用跑在宿主原生进程里，无虚拟机、无系统镜像，约 0.5GB 内存、秒开。
droidsim 运行时仅 macOS arm64 与 Linux x86_64，本应用也只发布这两个平台的包（不提供 Windows 版）；无 Play 服务/系统 UI，定位是「快速看 UI」而非替代模拟器。

## 能做什么

- 拖拽或填写 APK 路径，一键安装并运行（自动起 apksim adbd 实例、Safe-ADB 安装启动）
- 实时截图预览（control.sock `screenshot` 轮询）：点按、拖动滑动、长按、滚轮滚动、Ctrl/⌘+滚轮或双指捏合缩放、方向键滑动；全黑帧与截图失败会在画面上明示原因并可一键看 logcat
- Back / Home / 旋转 / 文本输入 / 视图树（dump-views）/ logcat / 停止实例
- 实例自动发现（`~/.apksim/run/*/control.sock`）、环境自检、深浅色

## 前置

1. Android CLI：macOS arm64 执行
   ```bash
   curl -fsSL https://dl.google.com/android/cli/latest/darwin_arm64/install.sh | bash
   ```
   Linux x86_64 执行 `curl -fsSL https://dl.google.com/android/cli/latest/linux_x86_64/install.sh | bash`。装完确认 `android --version`
   能输出版本号；首次运行 apksim 会再下载约 600MB droidsim 运行时包。
2. `adb` 已安装；包名自动识别需 `aapt2`（没有就手填包名）。应用会自动探测 `~/.local/bin`、Homebrew 与 Android SDK 等常见安装位置，从 Finder 启动也能找到，无需手动配置 PATH

## 开发

```bash
npm install
npm run tauri dev
cargo test -p droidsim-core
```

Linux 依赖：`libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev`

## 结构

- `crates/droidsim-core` — control.sock 客户端、启动编排、Safe-ADB、实例发现、环境探针（无 Tauri 依赖）
- `src-tauri` — Tauri 壳与 invoke 命令
- `src` — React 界面（哑渲染，状态来自 core）

control.sock 是上游未公开协议（Android CLI 1.1.17205650 实测），升级 CLI 后可能变化；
协议参考见 docs/PLAN.md。MIT OR Apache-2.0。
