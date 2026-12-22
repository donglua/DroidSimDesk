# DroidSimDesk 方案（摘要）

定位：droidsim 的轻量桌面控制台，不替代完整 QEMU AVD。单应用、宿主原生进程、
多实例管理、Safe-ADB、可视化检查。目标用户：Android/Compose/KMP 开发者、QA、AI Agent/CI。

选型：Tauri v2 + Rust + React 19/TS。core 禁止依赖 tauri crate；状态机与派生计算下沉 Rust；
帧抽象为框架无关 FrameBuffer，预留迁移 GPUI/Rune 的可能（约 65–70% 代码可复用）。

## 开工探针 H1–H9（未核实前不写死）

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

- M0 探针与骨架（本批）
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
