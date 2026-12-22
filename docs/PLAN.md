# DroidSimDesk 方案（摘要）

定位：droidsim 的轻量桌面控制台，不替代完整 QEMU AVD。单应用、宿主原生进程、
多实例管理、Safe-ADB、可视化检查。目标用户：Android/Compose/KMP 开发者、QA、AI Agent/CI。

选型：Tauri v2 + Rust + React 19/TS。core 禁止依赖 tauri crate；状态机与派生计算下沉 Rust；
帧抽象为框架无关 FrameBuffer，预留迁移 GPUI/Rune 的可能（约 65–70% 代码可复用）。

## 探针结论（2026-12-22，公开逆向资料核实）

control.sock 协议：一连接一命令 `COMMAND ARGS\n`，半关闭写端，回复 `OK <len>\n<payload>`
或 `ERR <msg>`；命令含 ping/dump-views/windows/display/screenshot/input/back/rotate/
location/sensor/am/quit/logcat。启动：`ANDROID_CLI_APKSIM=1 android apksim -- adbd
--headless --port P --instance NAME`，再 adb install + am start。adb 侧 input/screencap/
uiautomator 不可用、force-stop 卡约 30 秒，一律走 socket。参考：
https://gist.github.com/tajchert/c7e45d3c9037e4a82995e634a4856766（Android CLI 1.1.17205650）

## 原探针清单 H1–H9

1. droidsim CLI 参数与子命令
2. control.sock 帧协议（dump-views/screenshot/input/rotation/location/layers/quit）
3. 是否有帧流，还是只能 screenshot 轮询
4. 数据目录与冷快照方式
5. adb push/pull 可用性
6. 剪贴板通道
7. 传感器/电池模拟
8. logcat 来源
9. SIGPIPE 与多实例隔离（端口池 15555 起）

## 里程碑

- M0 探针与骨架 ✅
- M1+M2 合并落地：control.sock 客户端、APK 一键安装运行、截图预览点击触摸、Back/Home/旋转/文本/视图树/logcat ✅（假实例替身验证；真实 droidsim 待 Mac 实机）
- M1 生命周期与 Safe-ADB
- M2 MVP 界面闭环：启停、Back/Home/旋转、拖拽 APK 热重装、截图
- M3 日志监控与封板
- M4 多实例网格 / headless 预览
- M5 Inspector 与 GPS
- M6 冷快照 / 文件 / daemon 分离
- M7 Linux 与自动化测试
- M8 签名、自动更新、V1 发布

画面三级策略：原生窗口伴随（主交互）→ screenshot 自适应拉取（缩略图/Inspector）
→ 上游帧流或平台捕获（60fps，远期）。
