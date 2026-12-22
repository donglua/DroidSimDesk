# DroidSimDesk

安卓模拟桌面：基于 droidsim / android apksim 的轻量桌面控制台与多实例调试工作台。
Tauri v2 + Rust core + React/TypeScript。core 不依赖 Tauri，后续可拆 daemon 或迁移 GUI 框架。

## 状态

MVP 骨架：环境自检、实例发现（`~/.apksim/run/*/control.sock`）、实例状态机、
Safe-ADB 命令守卫、日志面板。真实 droidsim 契约（CLI 参数、socket 帧协议）待探针核实，
见 `docs/PLAN.md` 的 H1–H9 清单；未核实前不假装可用，界面会如实标注。

## 开发

```bash
npm install
npm run tauri dev
```

Linux 依赖：`libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev`

## 结构

- `crates/droidsim-core` — 状态机、Safe-ADB、实例发现、环境探针（无 Tauri 依赖）
- `src-tauri` — Tauri 壳与 invoke 命令
- `src` — React 界面（哑渲染，状态来自 core）
