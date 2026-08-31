import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { PhysicalPosition, currentMonitor, getCurrentWindow } from "@tauri-apps/api/window";
import { BehaviorEngine, DRAG_THRESHOLD, type BehaviorState } from "./behavior";
import {
  CHARACTER_EVENT,
  type CharacterPack,
  clearAssetCache,
  getStateImage,
  isStillImage,
  loadPack,
  preload,
  resolveBehaviorState,
  resolveMoodState,
} from "./character";
import { EFFECT_META, MOOD_META, formatPct, pctColorClass } from "./pet-states";
import * as speech from "./speech";
import {
  CLICK_THROUGH_EVENT,
  SNAPSHOT_EVENT,
  SPEECH_EVENT,
  type Effect,
  type Snapshot,
} from "./types";

const appWindow = getCurrentWindow();

const petEl = document.getElementById("pet") as HTMLDivElement;
const frameEl = document.getElementById("frame") as HTMLImageElement;
const svgEl = document.querySelector(".body") as SVGSVGElement;
const pctEl = document.getElementById("pct") as HTMLSpanElement;
const tagEl = document.getElementById("tag") as HTMLSpanElement;
const badgeEl = document.getElementById("badge") as HTMLDivElement;
const fxEl = document.getElementById("fx") as HTMLDivElement;

const ALL_MOOD_CLASSES = Object.values(MOOD_META).map((m) => m.cls);

let pack: CharacterPack | null = null;
let engine: BehaviorEngine | null = null;
let snapshot: Snapshot | null = null;
/** 行为引擎临时接管的动作；为 null 时由情绪决定 */
let actionOverride: string | null = null;
let lastEffects = new Set<Effect>();

// ---------------------------------------------------------------- 渲染

/** 当前该显示什么：行为动作优先于情绪 */
function applyVisual() {
  const mood = snapshot?.mood ?? "calm";
  const meta = MOOD_META[mood];

  petEl.classList.remove(...ALL_MOOD_CLASSES);
  petEl.classList.add(meta.cls);

  if (!pack) return;

  const state = actionOverride
    ? resolveBehaviorState(pack, actionOverride)
    : resolveMoodState(pack, mood);

  if (state === null) {
    // 这个角色没有素材：用内置 SVG（它的动作由上面那些 mood-* class 驱动）
    petEl.classList.remove("has-frame");
    frameEl.hidden = true;
    svgEl.style.display = "";
    return;
  }

  void showFrame(pack.id, state);
}

async function showFrame(packId: string, state: string) {
  const url = await getStateImage(packId, state);
  if (url === null) return;
  // 期间可能又换了角色，丢弃过期结果
  if (!pack || pack.id !== packId) return;
  frameEl.src = url;
  frameEl.hidden = false;
  svgEl.style.display = "none";
  petEl.classList.add("has-frame");
  // 静态图自己不会动，交给 CSS 补一层呼吸/蹦跳
  petEl.classList.toggle("still", isStillImage(pack, state));
}

function renderSnapshot(snap: Snapshot) {
  const previous = snapshot;
  snapshot = snap;
  applyVisual();

  const suspendedAll = snap.positions.length > 0 && snap.positions.every((p) => p.suspended);

  if (snap.mood === "no_data") {
    pctEl.textContent = "--";
    pctEl.className = "pct";
  } else {
    pctEl.textContent = formatPct(snap.driver_pct);
    pctEl.className = `pct ${pctColorClass(snap.driver_pct)}`;
  }

  // 标签优先显示异常，其次休市，最后才是驱动情绪的标的名
  if (snap.error) {
    tagEl.textContent = "数据异常";
  } else if (snap.degraded) {
    tagEl.textContent = "新浪备用源";
  } else if (suspendedAll) {
    tagEl.textContent = "停牌";
  } else if (snap.session !== "open" && snap.session !== "pre_open") {
    tagEl.textContent = snap.session_label;
  } else {
    tagEl.textContent = snap.driver_name ?? snap.driver_code ?? MOOD_META[snap.mood].label;
  }
  badgeEl.classList.toggle("degraded", Boolean(snap.error || snap.degraded));

  petEl.title = buildTooltip(snap);

  const fresh = playEffects(snap.effects);
  speech.announceEffects(fresh, snap);
  speech.announceSession(snap, previous);
}

function buildTooltip(snap: Snapshot): string {
  const lines = [`${snap.mood_label} · ${snap.session_label} · ${snap.updated_at_label}`];
  if (snap.total_pnl_pct !== null) {
    const amt = snap.total_pnl_amt !== null ? ` (${snap.total_pnl_amt.toFixed(0)}元)` : "";
    lines.push(`持仓浮盈 ${formatPct(snap.total_pnl_pct)}${amt}`);
  }
  if (snap.error) lines.push(`错误：${snap.error}`);
  if (pack) lines.push(`角色：${pack.name}`);
  lines.push("拖动可以扔出去 / 单击看持仓 / 右键菜单");
  return lines.join("\n");
}

/** 只在特效「从无到有」时播一次，返回这次新触发的那些 */
function playEffects(effects: Effect[]): Effect[] {
  const fresh = effects.filter((e) => !lastEffects.has(e));
  lastEffects = new Set(effects);
  if (fresh.length === 0) return [];

  const meta = EFFECT_META[fresh[0]];
  fxEl.textContent = meta.text;
  fxEl.className = "fx";
  void fxEl.offsetWidth; // 强制回流，重启动画
  fxEl.className = `fx show ${meta.cls}`;
  return fresh;
}

// ---------------------------------------------------------------- 拖拽

// 不用 appWindow.startDragging()：交给系统拖之后 webview 收不到鼠标事件，
// 既拿不到松手时的速度（做不了抛掷），也分不清「点击」和「拖动」。
// 这里用 pointer capture 自己搬窗口。

interface Sample {
  x: number;
  y: number;
  t: number;
}

let pressed = false;
let dragging = false;
let pressScreen = { x: 0, y: 0 };
let startWin = { x: 0, y: 0 };
let scaleFactor = 1;
let samples: Sample[] = [];

petEl.addEventListener("pointerdown", async (e) => {
  if (e.button !== 0) return;
  pressed = true;
  dragging = false;
  pressScreen = { x: e.screenX, y: e.screenY };
  samples = [];
  petEl.setPointerCapture(e.pointerId);

  const [pos, monitor] = await Promise.all([appWindow.outerPosition(), currentMonitor()]);
  startWin = { x: pos.x, y: pos.y };
  scaleFactor = monitor?.scaleFactor ?? 1;
});

petEl.addEventListener("pointermove", (e) => {
  if (!pressed) return;
  const dx = e.screenX - pressScreen.x;
  const dy = e.screenY - pressScreen.y;

  if (!dragging) {
    if (Math.abs(dx) + Math.abs(dy) < DRAG_THRESHOLD) return;
    dragging = true;
    engine?.beginDrag();
    setAction("drag");
  }

  // screenX/Y 是 CSS 像素，窗口坐标是物理像素，高 DPI 下要换算
  const x = Math.round(startWin.x + dx * scaleFactor);
  const y = Math.round(startWin.y + dy * scaleFactor);
  void appWindow.setPosition(new PhysicalPosition(x, y));

  samples.push({ x, y, t: performance.now() });
  if (samples.length > 5) samples.shift();
});

petEl.addEventListener("pointerup", (e) => {
  if (e.button !== 0) return;
  const wasClick = pressed && !dragging;
  pressed = false;
  petEl.releasePointerCapture(e.pointerId);

  if (wasClick) {
    void invoke("toggle_panel");
    return;
  }
  if (dragging) {
    dragging = false;
    const { vx, vy } = releaseVelocity();
    setAction(null);
    void engine?.endDrag(vx, vy);
  }
});

petEl.addEventListener("pointercancel", () => {
  pressed = false;
  dragging = false;
  setAction(null);
});

/** 用最后两个采样点算松手速度，换算成「像素 / 帧」（60fps 基准） */
function releaseVelocity(): { vx: number; vy: number } {
  if (samples.length < 2) return { vx: 0, vy: 0 };
  const last = samples[samples.length - 1];
  const prev = samples[samples.length - 2];
  const dt = Math.max(last.t - prev.t, 1);
  return {
    vx: ((last.x - prev.x) / dt) * 16.67,
    vy: ((last.y - prev.y) / dt) * 16.67,
  };
}

petEl.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  void invoke("toggle_panel");
});

// ---------------------------------------------------------------- 行为引擎

function setAction(name: string | null) {
  actionOverride = name;
  applyVisual();
}

function handleBehaviorState(state: BehaviorState) {
  setAction(state.kind === "action" ? state.name : null);
}

function handleFlip(facingLeft: boolean) {
  petEl.classList.toggle("face-left", facingLeft);
}

async function applyPack(next: CharacterPack) {
  const previousId = pack?.id;
  pack = next;
  if (previousId && previousId !== next.id) clearAssetCache(previousId);

  frameEl.style.width = `${next.size[0]}px`;
  frameEl.style.height = `${next.size[1]}px`;

  await preload(next);
  applyVisual();

  if (engine) {
    await engine.setPack(next);
  } else {
    engine = new BehaviorEngine(next, { onState: handleBehaviorState, onFlip: handleFlip });
    await engine.start();
  }
}

// ---------------------------------------------------------------- 启动

async function boot() {
  speech.initVoices();

  const [initialPack, initialSnap, config, clickThrough] = await Promise.all([
    loadPack(),
    invoke<Snapshot | null>("get_snapshot"),
    invoke<{ speech_alerts: boolean }>("get_config"),
    invoke<boolean>("is_click_through"),
  ]);

  speech.setEnabled(config.speech_alerts);
  await applyPack(initialPack);
  if (initialSnap) renderSnapshot(initialSnap);
  petEl.classList.toggle("click-through", clickThrough);
  engine?.setEnabled(!clickThrough);

  await listen<Snapshot>(SNAPSHOT_EVENT, (event) => renderSnapshot(event.payload));

  await listen<CharacterPack>(CHARACTER_EVENT, (event) => {
    void applyPack(event.payload);
  });

  await listen<boolean>(SPEECH_EVENT, (event) => {
    speech.setEnabled(event.payload);
  });

  await listen<boolean>(CLICK_THROUGH_EVENT, (event) => {
    petEl.classList.toggle("click-through", event.payload);
    // 穿透时点不到宠物，让它待在原地，别自己溜达走
    engine?.setEnabled(!event.payload);
  });
}

void boot();
