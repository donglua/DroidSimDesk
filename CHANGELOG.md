# Changelog

## v0.1.0 — 2026-12-22

首个可用版本。

- 拖拽或填写 APK 路径，一键安装并运行：自动起 apksim adbd 实例、Safe-ADB 安装启动，包名可由 aapt2 自动识别
- 实时截图预览（control.sock `screenshot` 轮询，可关自动刷新），点击画面即触摸，支持保存截图 PNG
- Back / Home / 旋转 / 文本输入 / 视图树（dump-views）/ logcat / 停止实例
- 实例自动发现（`~/.apksim/run/*/control.sock`）、环境自检（android/adb/aapt2）、深浅色切换
- Rust core 与 Tauri 壳分离：core 不依赖 Tauri，含状态机、Safe-ADB 守卫、control.sock 客户端
- 启动与刷新不卡界面：阻塞 I/O 移出主线程，环境自检只在启动与手动「重新检测」时跑，不再每 3 秒轮询
- Android CLI / adb / aapt2 自动探测常见安装位置（`~/.local/bin`、Homebrew、Android SDK），从 Finder 启动也能找到，无需手动配置 PATH
- 双平台构建：macOS（arm64 dmg）、Linux x86_64（AppImage/deb/rpm）。droidsim 运行时只支持这两个平台，不提供 Windows 包

已知限制：

- 真实 droidsim 全程（装 APK 启动）待 macOS 实机验证；control.sock 为上游未公开协议，升级 Android CLI 后可能变化
- 无 Play 服务/系统 UI，定位快速看 UI，不替代完整模拟器
- macOS 包未签名公证，首次打开可能需右键放行
