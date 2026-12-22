import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";

type ToolStatus = { name: string; found: boolean; path: string | null };
type EnvReport = { os: string; arch: string; tools: ToolStatus[]; discovered_instances: number };
type Instance = { id: string; run_dir: string; has_control_socket: boolean };

export default function App() {
  const [env, setEnv] = useState<EnvReport | null>(null);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [selected, setSelected] = useState<string>("");
  const [log, setLog] = useState<string[]>([]);
  const [dark, setDark] = useState(true);
  const [apk, setApk] = useState("");
  const [pkg, setPkg] = useState("");
  const [busy, setBusy] = useState(false);
  const [shot, setShot] = useState<string>("");
  const [autoShot, setAutoShot] = useState(true);
  const [text, setText] = useState("");
  const [panel, setPanel] = useState("");
  const imgRef = useRef<HTMLImageElement>(null);

  const envInFlight = useRef(false);
  const refreshInFlight = useRef(false);
  const grabInFlight = useRef(false);

  // Environment probe is comparatively expensive and rarely changes: run it
  // once at startup (and on demand via 重新检测), not on every poll tick.
  const refreshEnv = useCallback(async () => {
    if (envInFlight.current) return;
    envInFlight.current = true;
    try { setEnv(await invoke<EnvReport>("env_report")); }
    catch { /* preview mode */ }
    finally { envInFlight.current = false; }
  }, []);

  const refresh = useCallback(async () => {
    if (refreshInFlight.current) return;
    refreshInFlight.current = true;
    try {
      const [i, l] = await Promise.all([
        invoke<Instance[]>("list_instances"), invoke<string[]>("app_log")]);
      setInstances(i); setLog(l);
      setSelected((s) => s || i.find((x) => x.has_control_socket)?.id || i[0]?.id || "");
    } catch { /* preview mode */ }
    finally { refreshInFlight.current = false; }
  }, []);
  useEffect(() => {
    refreshEnv(); refresh();
    const t = setInterval(refresh, 3000); return () => clearInterval(t);
  }, [refresh, refreshEnv]);

  useEffect(() => {
    let un: (() => void) | undefined;
    getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "drop") {
        const f = e.payload.paths.find((p) => p.toLowerCase().endsWith(".apk"));
        if (f) setApk(f);
      }
    }).then((u) => { un = u; }).catch(() => {});
    return () => un?.();
  }, []);

  const grab = useCallback(async () => {
    if (!selected || grabInFlight.current) return;
    grabInFlight.current = true;
    try { setShot(await invoke<string>("screenshot", { instance: selected })); }
    catch { /* not running */ }
    finally { grabInFlight.current = false; }
  }, [selected]);
  useEffect(() => {
    grab();
    if (!autoShot) return;
    const t = setInterval(grab, 2000); return () => clearInterval(t);
  }, [grab, autoShot]);

  const ctl = async (command: string, show = false) => {
    if (!selected) return;
    try {
      const out = await invoke<string>("control", { instance: selected, command });
      if (show) setPanel(out.slice(0, 20000));
      setTimeout(grab, 350);
    } catch (e) { setPanel(String(e)); }
  };
  const launch = async () => {
    setBusy(true); setPanel("启动中…首次运行 Android CLI 会下载约 600MB 运行时包，请稍候。");
    try {
      const out = await invoke<string>("launch_apk", {
        apk, instance: selected || "desk1", port: 15555, package: pkg || null });
      setPanel(out); if (!selected) setSelected("desk1");
      await refresh(); setTimeout(grab, 800);
    } catch (e) { setPanel(String(e)); } finally { setBusy(false); }
  };
  const tap = (e: React.MouseEvent) => {
    const img = imgRef.current; if (!img || !selected) return;
    const r = img.getBoundingClientRect();
    const x = Math.round((e.clientX - r.left) / r.width * img.naturalWidth);
    const y = Math.round((e.clientY - r.top) / r.height * img.naturalHeight);
    ctl(`input tap ${x} ${y}`);
  };
  const runtimeReady = !!env?.tools.find((t) => t.name === "android")?.found;

  return (
    <div className={dark ? "app dark" : "app light"}>
      <header className="topbar">
        <div className="brand"><span className="logo">▣</span> DroidSimDesk
          <span className="subtitle">安卓模拟桌面</span></div>
        <div className="top-actions">
          <span className={runtimeReady ? "pill ok" : "pill warn"}>
            {runtimeReady ? "Android CLI 已就绪" : "未检测到 Android CLI"}</span>
          <button onClick={() => setDark(!dark)}>{dark ? "浅色" : "深色"}</button>
        </div>
      </header>
      <main className="layout">
        <aside className="sidebar">
          <h2>运行 APK</h2>
          <input className="field" placeholder="APK 路径（或拖拽 APK 到窗口）" value={apk}
            onChange={(e) => setApk(e.target.value)} />
          <input className="field" placeholder="包名（留空自动识别，需 aapt2）" value={pkg}
            onChange={(e) => setPkg(e.target.value)} />
          <button className="primary wide" disabled={busy || !apk} onClick={launch}>
            {busy ? "启动中…" : "▶ 安装并运行"}</button>
          {!runtimeReady && <p className="hint">{env?.os === "macos"
            ? "先装 Android CLI：curl -fsSL https://dl.google.com/android/cli/latest/darwin_arm64/install.sh | bash"
            : env?.os === "windows"
              ? "Windows 上 droidsim 运行时暂不支持（仅 macOS arm64 / Linux x86_64），界面可预览。"
              : "先装 Android CLI（Linux 版）；装好后点「重新检测」，无需手动配置 PATH。"}
            droidsim 藏在 ANDROID_CLI_APKSIM=1 开关后，本应用会自动带上。</p>}
          <h2>实例</h2>
          {instances.length === 0
            ? <div className="empty"><p>暂无实例</p>
                <p className="hint">运行一个 APK 后，实例会出现在 ~/.apksim/run 下并自动列出。</p></div>
            : instances.map((i) => (
              <div key={i.id} className={i.id === selected ? "instance sel" : "instance"}
                onClick={() => setSelected(i.id)}>
                <span className={i.has_control_socket ? "dot on" : "dot"} />
                <div><div>{i.id}</div><div className="hint">{i.run_dir}</div></div>
              </div>))}
          <h2>环境自检 <button onClick={refreshEnv}>重新检测</button></h2>
          <div className="env">
            <div>{env ? `${env.os} / ${env.arch}` : "预览模式"}</div>
            {env?.tools.map((t) => (
              <div key={t.name} className="tool">
                <span className={t.found ? "dot on" : "dot off"} />
                {t.name}<span className="hint">{t.path ?? "未找到"}</span>
              </div>))}
          </div>
        </aside>
        <section className="stage">
          <div className="phone">
            {shot
              ? <img ref={imgRef} src={shot} className="shot" onClick={tap} alt="droidsim 画面（点击即触摸）" />
              : <div className="phone-screen"><div className="phone-title">画面预览</div>
                  <p>实例运行后这里显示实时截图，<br/>点击画面即发送触摸。</p></div>}
          </div>
          <div className="controls">
            <button disabled={!selected} onClick={() => ctl("back")}>◀ Back</button>
            <button disabled={!selected} onClick={() => ctl("input key HOME")}>● Home</button>
            <button disabled={!selected} onClick={() => ctl("rotate right")}>⟳ 旋转</button>
            <button disabled={!selected} onClick={grab}>📷 截图</button>
            <button disabled={!shot} onClick={() => { const a = document.createElement("a");
              a.href = shot; a.download = `droidsimdesk-${selected}.png`; a.click(); }}>保存截图</button>
            <label className="check"><input type="checkbox" checked={autoShot}
              onChange={(e) => setAutoShot(e.target.checked)} /> 自动刷新</label>
            <button disabled={!selected} onClick={() => ctl("dump-views", true)}>视图树</button>
            <button disabled={!selected} onClick={() => ctl("logcat -t 200", true)}>logcat</button>
            <button disabled={!selected} onClick={async () => {
              await invoke("stop_instance", { instance: selected }).catch(() => {});
              setShot(""); refresh(); }}>■ 停止</button>
          </div>
          <div className="controls">
            <input className="field grow" placeholder="输入文本发送到焦点输入框" value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter" && text) {
                ctl(`input text ${JSON.stringify(text)}`); setText(""); } }} />
            <button disabled={!selected || !text} onClick={() => {
              ctl(`input text ${JSON.stringify(text)}`); setText(""); }}>发送</button>
          </div>
          {panel && <pre className="panel">{panel}</pre>}
        </section>
      </main>
      <footer className="drawer">
        <div className="drawer-head">日志</div>
        <pre>{log.join("\n")}</pre>
      </footer>
    </div>
  );
}
