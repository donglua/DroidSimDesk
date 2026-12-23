import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  blackRatio, classifyGesture, gestureCommand, pinchCommand,
  scrollCommand, toDevicePoint, type Point,
} from "./gesture";

type ToolStatus = { name: string; found: boolean; path: string | null };
type EnvReport = { os: string; arch: string; tools: ToolStatus[]; discovered_instances: number };
type InstanceStatus =
  | "running"
  | "starting"
  | "stopped-missing-socket"
  | "stopped-dead-socket"
  | "permission-denied"
  | "timeout"
  | "invalid-socket-file"
  | "unknown-error";
type Instance = {
  id: string;
  run_dir: string;
  has_control_socket: boolean;
  status: InstanceStatus;
  managed: boolean;
};

const statusLabel = (s: InstanceStatus) => {
  switch (s) {
    case "running": return "运行中";
    case "starting": return "启动中";
    case "stopped-dead-socket": return "已退出（残留死 socket）";
    case "stopped-missing-socket": return "已停止（残留目录）";
    case "permission-denied": return "权限不足";
    case "timeout": return "连接超时";
    case "invalid-socket-file": return "Socket 文件异常";
    default: return "状态异常";
  }
};
const isCleanable = (s: InstanceStatus) =>
  s === "stopped-missing-socket" || s === "stopped-dead-socket";
type Frame = { w: number; h: number; at: string; black: boolean };

// Never surface raw socket/OS errors: a missing control.sock is simply
// "instance not running" (leftover run dir), whatever the backend phrasing.
const friendlyError = (e: unknown) => {
  const m = String(e);
  // Keep a trimmed raw summary so a mapped message stays diagnosable.
  const raw = m.trim().replace(/\s+/g, " ").slice(0, 200);
  if (/权限不足|Permission denied|EACCES/i.test(m)) return m;
  if (/不是有效的 Unix Socket|符号链接/i.test(m)) return m;
  if (/超时|Timed out/i.test(m)) return m;
  if (/unable to resolve Intent/i.test(m))
    return `APK 已安装但找不到可启动的入口（无 MAIN/LAUNCHER activity），请确认这是可直接打开的完整 APK 后重试。原始摘要：${raw}`;
  return /os error 2|No such file|instance not running/i.test(m)
    ? `实例未运行：先在左侧填 APK 路径点「安装并运行」，或清理残留实例目录。原始摘要：${raw}`
    : m;
};

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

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
  const [shotError, setShotError] = useState<string>("");
  const [frame, setFrame] = useState<Frame | null>(null);
  const [autoShot, setAutoShot] = useState(true);
  const [text, setText] = useState("");
  const [panel, setPanel] = useState("");
  const [panelTitle, setPanelTitle] = useState("");
  const [gestureHint, setGestureHint] = useState("");
  const [logOpen, setLogOpen] = useState(true);
  const imgRef = useRef<HTMLImageElement>(null);
  const logRef = useRef<HTMLPreElement>(null);

  const envInFlight = useRef(false);
  const refreshInFlight = useRef(false);
  const grabInFlight = useRef(false);
  const refreshSeq = useRef(0);
  const grabSeq = useRef(0);
  const ctlSeq = useRef(0);
  const grabTimer = useRef<number | null>(null);
  const selectedRef = useRef<string>("");
  const instancesRef = useRef<Instance[]>([]);
  selectedRef.current = selected;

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
    // Seq tokens drop stale responses; the in-flight guard additionally
    // stops the 3s poll piling up probe connections on a slow backend.
    if (refreshInFlight.current) return;
    refreshInFlight.current = true;
    const seq = ++refreshSeq.current;
    try {
      const [i, l] = await Promise.all([
        invoke<Instance[]>("list_instances"), invoke<string[]>("app_log")]);
      if (seq !== refreshSeq.current) return;
      setInstances(i); instancesRef.current = i; setLog(l);
      // Auto-select only a running (or currently starting) instance.
      setSelected((s) =>
        (s && i.some((x) => x.id === s) ? s : "")
        || i.find((x) => x.status === "running")?.id
        || i.find((x) => x.status === "starting")?.id || "");
    } catch { /* preview mode */ }
    finally { refreshInFlight.current = false; }
  }, []);
  useEffect(() => {
    refreshEnv(); refresh();
    const t = setInterval(refresh, 3000); return () => clearInterval(t);
  }, [refresh, refreshEnv]);
  useEffect(() => {
    const el = logRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [log, logOpen]);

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

  const grab = useCallback(async (explicitTarget?: string) => {
    const target = explicitTarget || selected;
    if (!target || grabInFlight.current) return;
    // Only poll instances whose control socket is actually alive.
    const known = instancesRef.current.find((x) => x.id === target);
    if (known && known.status !== "running") return;
    grabInFlight.current = true;
    const seq = ++grabSeq.current;
    try {
      const url = await invoke<string>("screenshot", { instance: target });
      if (seq !== grabSeq.current || selectedRef.current !== target) return;
      if (!url.startsWith("data:image/png;base64,") || url.length < 100) {
        throw new Error("截图返回为空或不是 PNG");
      }
      setShot(url);
      setShotError("");
    } catch (e) {
      if (seq !== grabSeq.current || selectedRef.current !== target) return;
      // Never fail silently: a black/stale preview with no reason is the
      // exact confusion this state exists to prevent.
      setShotError(friendlyError(e));
    } finally { grabInFlight.current = false; }
  }, [selected]);
  useEffect(() => {
    grabSeq.current++;
    if (grabTimer.current !== null) {
      clearTimeout(grabTimer.current);
      grabTimer.current = null;
    }
    setShot(""); setFrame(null); setShotError("");
    grab();
    if (!autoShot) return;
    const t = setInterval(grab, 2000);
    return () => {
      clearInterval(t);
      grabSeq.current++;
      if (grabTimer.current !== null) {
        clearTimeout(grabTimer.current);
        grabTimer.current = null;
      }
    };
  }, [grab, autoShot]);

  // Inspect each decoded frame: dimensions, arrival time, all-black check.
  const onShotLoad = () => {
    const img = imgRef.current;
    if (!img) return;
    let black = false;
    try {
      const c = document.createElement("canvas");
      c.width = 54; c.height = 120;
      const ctx = c.getContext("2d");
      if (ctx) {
        ctx.drawImage(img, 0, 0, c.width, c.height);
        black = blackRatio(ctx.getImageData(0, 0, c.width, c.height).data) > 0.98;
      }
    } catch { /* canvas unavailable: leave black=false */ }
    setFrame({
      w: img.naturalWidth, h: img.naturalHeight,
      at: new Date().toLocaleTimeString(), black,
    });
  };

  const ctl = useCallback(async (command: string, show = false, title = "") => {
    const target = selected;
    if (!target) return;
    const seq = ++ctlSeq.current;
    try {
      const out = await invoke<string>("control", { instance: target, command });
      if (seq !== ctlSeq.current || selectedRef.current !== target) return;
      if (show) { setPanel(out.slice(0, 20000)); setPanelTitle(title || command); }
      if (grabTimer.current !== null) clearTimeout(grabTimer.current);
      grabTimer.current = window.setTimeout(() => {
        if (selectedRef.current === target) grab();
      }, 350);
    } catch (e) {
      if (seq !== ctlSeq.current || selectedRef.current !== target) return;
      setPanel(friendlyError(e)); setPanelTitle("命令失败");
    }
  }, [selected, grab]);

  const launch = async () => {
    setBusy(true);
    setPanelTitle("启动");
    setPanel("启动中…首次运行 Android CLI 会下载约 600MB 运行时包，请稍候。");
    try {
      const out = await invoke<string>("launch_apk", {
        apk, instance: selected || null, port: null, package: pkg || null });
      const m = out.match(/^INSTANCE=([^\n]+)\n?/);
      const launchedId = m ? m[1] : selected;
      setPanel(m ? out.slice(m[0].length) : out);
      setPanelTitle("启动结果");
      if (launchedId) { selectedRef.current = launchedId; setSelected(launchedId); }
      await refresh();
      // The first frames after am start are often black while the app draws
      // its first window; retry a few times instead of sitting on black.
      // Pass the id explicitly: this closure's `selected` is still the
      // pre-launch value when no instance was selected before.
      for (const wait of [600, 1500, 3000]) { await sleep(wait); await grab(launchedId); }
    } catch (e) { setPanel(friendlyError(e)); setPanelTitle("启动失败"); }
    finally { setBusy(false); }
  };

  const cleanupStale = async (id: string) => {
    try {
      await invoke("cleanup_stale_instance", { instance: id });
      if (selected === id) { setSelected(""); setShot(""); setFrame(null); setShotError(""); }
      await refresh();
    } catch (e) { setPanel(friendlyError(e)); setPanelTitle("清理失败"); }
  };

  // ---- gestures -----------------------------------------------------------
  const pointers = useRef(new Map<number, { clientX: number; clientY: number }>());
  const gestureStart = useRef<{ at: number; clientX: number; clientY: number; dev: Point } | null>(null);
  const pinchStart = useRef<{ dist: number; center: Point; at: number } | null>(null);
  const wheelAcc = useRef({ dy: 0, dx: 0, at: 0, dev: null as Point | null });

  const devicePoint = (clientX: number, clientY: number): Point | null => {
    const img = imgRef.current;
    if (!img || !img.naturalWidth) return null;
    return toDevicePoint(clientX, clientY, img.getBoundingClientRect(),
      { width: img.naturalWidth, height: img.naturalHeight });
  };

  const onPointerDown = (e: React.PointerEvent) => {
    if (!selected || !shot) return;
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
    pointers.current.set(e.pointerId, { clientX: e.clientX, clientY: e.clientY });
    if (pointers.current.size === 2) {
      const [a, b] = [...pointers.current.values()];
      const center = devicePoint((a.clientX + b.clientX) / 2, (a.clientY + b.clientY) / 2);
      const img = imgRef.current;
      if (center && img) {
        const scale = img.naturalWidth / img.getBoundingClientRect().width;
        pinchStart.current = {
          dist: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) * scale / 2,
          center, at: performance.now(),
        };
      }
      gestureStart.current = null;
      return;
    }
    const dev = devicePoint(e.clientX, e.clientY);
    if (dev) {
      gestureStart.current = { at: performance.now(), clientX: e.clientX, clientY: e.clientY, dev };
    }
  };

  const onPointerMove = (e: React.PointerEvent) => {
    if (pointers.current.has(e.pointerId)) {
      pointers.current.set(e.pointerId, { clientX: e.clientX, clientY: e.clientY });
    }
  };

  const onPointerUp = async (e: React.PointerEvent) => {
    const wasPinch = pinchStart.current;
    if (wasPinch && pointers.current.size === 2) {
      // First finger lifts: measure final spread against the other finger's
      // last known position, then send one pinch command.
      const other = [...pointers.current.entries()]
        .find(([id]) => id !== e.pointerId)?.[1];
      const img = imgRef.current;
      pinchStart.current = null;
      pointers.current.delete(e.pointerId);
      if (other && img) {
        const scale = img.naturalWidth / img.getBoundingClientRect().width;
        const endDist = Math.hypot(e.clientX - other.clientX, e.clientY - other.clientY)
          * scale / 2;
        setGestureHint(endDist > wasPinch.dist ? "双指放大" : "双指缩小");
        await ctl(pinchCommand(wasPinch.center, wasPinch.dist, endDist,
          performance.now() - wasPinch.at));
      }
      return;
    }
    pointers.current.delete(e.pointerId);
    if (wasPinch) return; // second finger of a finished pinch
    const start = gestureStart.current;
    gestureStart.current = null;
    if (!start || !selected) return;
    const dev = devicePoint(e.clientX, e.clientY) ?? start.dev;
    const cssDist = Math.hypot(e.clientX - start.clientX, e.clientY - start.clientY);
    const g = classifyGesture(start.dev, dev, performance.now() - start.at, cssDist);
    const cmds = gestureCommand(g);
    if (g.kind === "long-press") {
      setGestureHint(`长按 ${g.at.x},${g.at.y}`);
      await ctl(cmds[0]);
      await sleep(g.ms);
      await ctl(cmds[1]);
    } else {
      setGestureHint(g.kind === "tap"
        ? `点按 ${g.at.x},${g.at.y}`
        : `滑动 ${g.from.x},${g.from.y} → ${g.to.x},${g.to.y}`);
      await ctl(cmds[0]);
    }
  };

  const onWheel = (e: React.WheelEvent) => {
    if (!selected || !shot) return;
    const dev = devicePoint(e.clientX, e.clientY);
    if (!dev) return;
    if (e.ctrlKey || e.metaKey) {
      // Trackpad pinch arrives as ctrl+wheel in WebKit.
      const r2 = 240 * Math.exp(-e.deltaY / 240);
      setGestureHint(e.deltaY < 0 ? "放大" : "缩小");
      ctl(pinchCommand(dev, 240, r2, 200));
      return;
    }
    const acc = wheelAcc.current;
    acc.dy += e.deltaY; acc.dx += e.deltaX; acc.dev = dev;
    const now = performance.now();
    if (now - acc.at < 120) return; // throttle: one scroll per 120ms
    acc.at = now;
    const cmd = scrollCommand(dev, acc.dy, acc.dx);
    acc.dy = 0; acc.dx = 0;
    setGestureHint("滚轮滚动");
    ctl(cmd);
  };

  const onStageKey = (e: React.KeyboardEvent) => {
    if (!selected || !frame) return;
    const cx = Math.round(frame.w / 2), cy = Math.round(frame.h / 2);
    const dx = Math.round(frame.w * 0.35), dy = Math.round(frame.h * 0.3);
    const swipe = (x1: number, y1: number, x2: number, y2: number) =>
      ctl(`input swipe ${x1} ${y1} ${x2} ${y2} 250`);
    switch (e.key) {
      case "ArrowUp": swipe(cx, cy + dy, cx, cy - dy); break;
      case "ArrowDown": swipe(cx, cy - dy, cx, cy + dy); break;
      case "ArrowLeft": swipe(cx + dx, cy, cx - dx, cy); break;
      case "ArrowRight": swipe(cx - dx, cy, cx + dx, cy); break;
      case "Escape": case "Backspace": ctl("back"); break;
      case "Enter": ctl("input key ENTER"); break;
      default: return;
    }
    e.preventDefault();
    setGestureHint(`键盘 ${e.key}`);
  };

  const runtimeReady = !!env?.tools.find((t) => t.name === "android")?.found;
  const selectedInstance = instances.find((i) => i.id === selected);
  const selectedRunning = selectedInstance?.status === "running";
  const selectedStarting = selectedInstance?.status === "starting";
  const frameState = selected && selectedStarting ? "实例启动中"
    : selected && !selectedRunning ? (selectedInstance ? statusLabel(selectedInstance.status) : "实例未运行")
    : shotError ? "截图失败"
    : !selected ? "未选实例"
    : !shot ? "等待首帧"
    : frame?.black ? "全黑帧（应用可能未启动或正在启动）"
    : "画面正常";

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
          <section>
            <h2>运行 APK</h2>
            <input className="field" placeholder="APK 路径（或拖拽 APK 到窗口）" value={apk}
              title={apk} onChange={(e) => setApk(e.target.value)} />
            <input className="field" placeholder="包名（留空自动识别，需 aapt2）" value={pkg}
              onChange={(e) => setPkg(e.target.value)} />
            <button className="primary wide" disabled={busy || !apk} onClick={launch}>
              {busy ? "启动中…" : "▶ 安装并运行"}</button>
            {!runtimeReady && <p className="hint">{env?.os === "macos"
              ? "先装 Android CLI：curl -fsSL https://dl.google.com/android/cli/latest/darwin_arm64/install.sh | bash"
              : "先装 Android CLI（Linux 版）；装好后点「重新检测」，无需手动配置 PATH。"}
              droidsim 藏在 ANDROID_CLI_APKSIM=1 开关后，本应用会自动带上。</p>}
          </section>
          <section>
            <h2>实例</h2>
            {instances.length === 0
              ? <div className="empty"><p>暂无实例</p>
                  <p className="hint">运行一个 APK 后，实例会出现在 ~/.apksim/run 下并自动列出。</p></div>
              : instances.map((i) => (
                <div key={i.id} className={i.id === selected ? "instance sel" : "instance"}
                  onClick={() => setSelected(i.id)} title={i.run_dir}>
                  <span className={i.status === "running" ? "dot on" : i.status === "starting" ? "dot" : "dot off"} />
                  <div className="instance-text">
                    <div className="ellipsis">{i.id}{i.managed ? " · 托管" : ""}</div>
                    <div className="hint ellipsis">
                      {statusLabel(i.status)} · {i.run_dir}
                    </div>
                  </div>
                  {isCleanable(i.status) && (
                    <button title="删除残留实例目录"
                      onClick={(e) => { e.stopPropagation(); cleanupStale(i.id); }}>
                      清理残留
                    </button>)}
                </div>))}
          </section>
          <section>
            <h2>环境自检 <button onClick={refreshEnv}>重新检测</button></h2>
            <div className="env">
              <div>{env ? `${env.os} / ${env.arch}` : "预览模式"}</div>
              {env?.tools.map((t) => (
                <div key={t.name} className="tool" title={t.path ?? "未找到"}>
                  <span className={t.found ? "dot on" : "dot off"} />
                  <span className="tool-name">{t.name}</span>
                  <span className="hint ellipsis">{t.path ?? "未找到"}</span>
                </div>))}
            </div>
          </section>
        </aside>
        <section className="stage" tabIndex={0} onKeyDown={onStageKey}
          aria-label="设备画面，支持点按、滑动、长按、滚轮与方向键">
          <div className="stage-head">
            <span className={frame?.black || shotError ? "pill warn" : "pill ok"}>{frameState}</span>
            <span className="hint">
              {selected || "无实例"}
              {frame ? ` · ${frame.w}×${frame.h} · ${frame.at}` : ""}
              {gestureHint ? ` · ${gestureHint}` : ""}
            </span>
            <span className="spacer" />
            <label className="check"><input type="checkbox" checked={autoShot}
              onChange={(e) => setAutoShot(e.target.checked)} /> 自动刷新</label>
            <button disabled={!selectedRunning} onClick={() => grab()}>📷 截图</button>
            <button disabled={!shot} onClick={() => { const a = document.createElement("a");
              a.href = shot; a.download = `droidsimdesk-${selected}.png`; a.click(); }}>保存截图</button>
          </div>
          <div className="phone-wrap">
            <div className="phone">
              {shot
                ? <>
                    <img ref={imgRef} src={shot} className="shot" alt="droidsim 画面"
                      draggable={false} onLoad={onShotLoad}
                      onPointerDown={onPointerDown} onPointerMove={onPointerMove}
                      onPointerUp={onPointerUp} onPointerCancel={onPointerUp}
                      onWheel={onWheel} />
                    {(frame?.black || shotError) && (
                      <div className="frame-overlay">
                        <p>{shotError ? "截图失败" : "画面全黑"}</p>
                        <p className="hint">{shotError
                          || "实例在跑但应用还没画出首帧，或应用已退出。可以等几秒、点重新截图，或看 logcat。"}</p>
                        <div className="controls">
                          <button onClick={() => grab()}>重新截图</button>
                          <button disabled={!selected}
                            onClick={() => ctl("logcat -t 200", true, "logcat")}>看 logcat</button>
                        </div>
                      </div>)}
                  </>
                : <div className="phone-screen"><div className="phone-title">画面预览</div>
                    {selected && !selectedRunning ? <>
                      <p>实例 {selected}：{selectedInstance ? statusLabel(selectedInstance.status) : "未运行"}</p>
                      <p className="hint">{selectedStarting
                        ? "实例正在启动中，等待 control.sock 就绪…"
                        : "当前无法连接到有效的 control.sock。"}
                        {apk ? "点下面按钮即可重新安装并运行。" : "先在左侧填 APK 路径，再点「安装并运行」。"}</p>
                      <div className="controls">
                        <button className="primary" disabled={busy || !apk} onClick={launch}>
                          {busy ? "启动中…" : "▶ 安装并运行"}</button>
                        {selectedInstance && isCleanable(selectedInstance.status) && (
                          <button onClick={() => cleanupStale(selected)}>清理残留目录</button>)}
                      </div>
                    </> : <>
                      <p>{shotError || "实例运行后这里显示实时截图。"}</p>
                      <p className="hint">点按 / 滑动 / 长按 / 滚轮 / 双指捏合 / 方向键都可操作</p>
                      {selected && <button onClick={() => grab()}>重新截图</button>}
                    </>}
                  </div>}
            </div>
          </div>
          <div className="controls">
            <button disabled={!selectedRunning} onClick={() => ctl("back")}>◀ Back</button>
            <button disabled={!selectedRunning} onClick={() => ctl("input key HOME")}>● Home</button>
            <button disabled={!selectedRunning} onClick={() => ctl("rotate right")}>⟳ 旋转</button>
            <button disabled={!selectedRunning} onClick={() => ctl("dump-views", true, "视图树")}>视图树</button>
            <button disabled={!selectedRunning} onClick={() => ctl("logcat -t 200", true, "logcat")}>logcat</button>
            <button disabled={!selectedRunning} onClick={async () => {
              await invoke("stop_instance", { instance: selected }).catch(() => {});
              setShot(""); setFrame(null); refresh(); }}>■ 停止</button>
            <input className="field grow" placeholder="输入文本发送到焦点输入框" value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter" && text) {
                ctl(`input text ${JSON.stringify(text)}`); setText(""); } }} />
            <button disabled={!selectedRunning || !text} onClick={() => {
              ctl(`input text ${JSON.stringify(text)}`); setText(""); }}>发送</button>
          </div>
          <p className="hint gesture-help">
            手势：点按、拖动滑动、按住长按、滚轮滚动、Ctrl/⌘+滚轮或双指捏合缩放；
            点画面后方向键滑动、Esc 返回、Enter 确认。黑边区域不发送触摸。
          </p>
          {panel && (
            <div className="panel-wrap">
              <div className="panel-head">
                <span>{panelTitle || "输出"}</span>
                <button onClick={() => setPanel("")}>关闭</button>
              </div>
              <pre className="panel">{panel}</pre>
            </div>)}
        </section>
      </main>
      <footer className={logOpen ? "drawer" : "drawer closed"}>
        <div className="drawer-head">
          <span>日志</span>
          <button onClick={() => setLogOpen(!logOpen)}>{logOpen ? "收起" : "展开"}</button>
        </div>
        {logOpen && <pre ref={logRef}>{log.join("\n")}</pre>}
      </footer>
    </div>
  );
}
