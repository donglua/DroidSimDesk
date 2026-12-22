import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type ToolStatus = { name: string; found: boolean; path: string | null };
type EnvReport = { os: string; arch: string; tools: ToolStatus[]; discovered_instances: number };
type Instance = { id: string; run_dir: string; has_control_socket: boolean };

const demoEnv: EnvReport = {
  os: "preview", arch: "preview", discovered_instances: 0,
  tools: [
    { name: "droidsim", found: false, path: null },
    { name: "apksim", found: false, path: null },
    { name: "adb", found: false, path: null },
  ],
};

export default function App() {
  const [env, setEnv] = useState<EnvReport>(demoEnv);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [log, setLog] = useState<string[]>(["界面预览模式：未连接 Tauri core"]);
  const [dark, setDark] = useState(true);

  useEffect(() => {
    invoke<EnvReport>("env_report").then(setEnv).catch(() => {});
    invoke<Instance[]>("list_instances").then(setInstances).catch(() => {});
    invoke<string[]>("app_log").then(setLog).catch(() => {});
  }, []);

  const runtimeReady = env.tools.some((t) => t.found && t.name !== "adb");

  return (
    <div className={dark ? "app dark" : "app light"}>
      <header className="topbar">
        <div className="brand"><span className="logo">▣</span> DroidSimDesk
          <span className="subtitle">安卓模拟桌面</span></div>
        <div className="top-actions">
          <span className={runtimeReady ? "pill ok" : "pill warn"}>
            {runtimeReady ? "运行时已就绪" : "未检测到 droidsim"}
          </span>
          <button onClick={() => setDark(!dark)}>{dark ? "浅色" : "深色"}</button>
          <button className="primary" disabled={!runtimeReady}>＋ 新建实例</button>
        </div>
      </header>
      <main className="layout">
        <aside className="sidebar">
          <h2>实例</h2>
          {instances.length === 0 ? (
            <div className="empty">
              <p>暂无实例</p>
              <p className="hint">未发现 ~/.apksim/run 下的实例目录。装好 droidsim 并启动一个应用后，这里会自动列出。</p>
            </div>
          ) : instances.map((i) => (
            <div className="instance" key={i.id}>
              <span className={i.has_control_socket ? "dot on" : "dot"} />
              <div><div>{i.id}</div><div className="hint">{i.run_dir}</div></div>
            </div>
          ))}
          <h2>环境自检</h2>
          <div className="env">
            <div>{env.os} / {env.arch}</div>
            {env.tools.map((t) => (
              <div key={t.name} className="tool">
                <span className={t.found ? "dot on" : "dot off"} />
                {t.name}<span className="hint">{t.path ?? "未找到"}</span>
              </div>
            ))}
          </div>
        </aside>
        <section className="stage">
          <div className="phone">
            <div className="phone-screen">
              <div className="phone-title">伴随窗口模式</div>
              <p>应用画面由 droidsim 原生窗口呈现，<br/>这里做控制与检查。</p>
              <p className="hint">Back / Home / 旋转 / 截图 / 热重装<br/>将在契约探针（H1–H9）核实后接通。</p>
            </div>
          </div>
          <div className="controls">
            {["◀ Back", "● Home", "⟳ 旋转", "📷 截图", "⬆ 拖拽 APK 热重装"].map((c) => (
              <button key={c} disabled={!runtimeReady}>{c}</button>
            ))}
          </div>
        </section>
      </main>
      <footer className="drawer">
        <div className="drawer-head">日志</div>
        <pre>{log.join("\n")}</pre>
      </footer>
    </div>
  );
}
