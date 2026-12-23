# Changelog

## Unreleased

- 启动更可靠：安装结果按输出校验（失败先报错、不再继续启动并甩原始英文错误），安装后确认包已注册，launcher 入口依次用 resolve-activity 显式组件、MAIN 入口、Intent、monkey 启动，每步按输出判定成败；找不到入口时给出中文可操作提示
- 实例已退出（残留死 socket）时点「安装并运行」自动清理残留并重启，不再要求手动清理；端口被上次残留进程占用时自动换空闲端口，apksim 进程提前退出会带原始输出自动重试一次；停止实例终止整个进程组，不再留下占用端口的孤儿进程

## v0.1.0 — 2026-12-23

首个可用版本。

- 拖拽或填写 APK 路径，一键安装并运行：自动起 apksim adbd 实例、Safe-ADB 安装启动，包名可由 aapt2 自动识别
- 实时截图预览（control.sock `screenshot` 轮询，可关自动刷新），支持保存截图 PNG；手势操作：点按、拖动滑动、长按、滚轮滚动、Ctrl/⌘+滚轮或双指捏合缩放、方向键滑动，黑边区域不发送触摸
- 黑屏不再无声：全黑帧与截图失败在画面上明示状态、帧尺寸与时间，可重新截图或看 logcat；启动后自动重试首帧。布局改为画面按窗口高度自适应、侧栏独立滚动、输出与日志可收起，路径省略显示且悬停看全文
- Back / Home / 旋转 / 文本输入 / 视图树（dump-views）/ logcat / 停止实例
- 实例生命周期：运行中 / 启动中 / 已停止（残留目录）/ 已退出（残留死 socket）/ 权限不足等状态明示，残留目录可一键清理，实例未运行时不再报原始 socket 错误；同包名多实例自动分配唯一实例名与端口
- 实例自动发现（`~/.apksim/run/*/control.sock`）、环境自检（android/adb/aapt2）、深浅色切换
- Rust core 与 Tauri 壳分离：core 不依赖 Tauri，含状态机、Safe-ADB 守卫、control.sock 客户端
- 启动与刷新不卡界面：阻塞 I/O 移出主线程，环境自检只在启动与手动「重新检测」时跑，不再每 3 秒轮询
- Android CLI / adb / aapt2 自动探测常见安装位置（`~/.local/bin`、Homebrew、Android SDK），从 Finder 启动也能找到，无需手动配置 PATH
- 双平台构建：macOS（arm64 dmg）、Linux x86_64（AppImage/deb/rpm）。droidsim 运行时只支持这两个平台，不提供 Windows 包

已知限制：

- 真实 droidsim 全程（装 APK 启动）待 macOS 实机验证；control.sock 为上游未公开协议，升级 Android CLI 后可能变化
- 无 Play 服务/系统 UI，定位快速看 UI，不替代完整模拟器
- macOS 包未签名公证，首次打开可能需右键放行
