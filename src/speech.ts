/**
 * 语音播报：涨停 / 跌停 / 急拉 / 跳水这类事件让宠物开口说一句。
 *
 * 直接用 WebView2 自带的 SpeechSynthesis，不引入任何 TTS 模型或依赖，
 * 中文声音由系统提供（Windows 10/11 自带「Microsoft Huihui / Yaoyao」等）。
 */
import type { Effect, Snapshot } from "./types";

let enabled = false;
let voice: SpeechSynthesisVoice | null = null;

/** 同一句话在冷却期内不重复念，避免连续几轮轮询一直说 */
const COOLDOWN_MS = 60_000;
const lastSpoken = new Map<string, number>();

export function setEnabled(value: boolean) {
  enabled = value;
  if (!enabled) window.speechSynthesis?.cancel();
}

export function isEnabled(): boolean {
  return enabled;
}

/** 挑一个中文声音；系统没有中文声音时用默认声音 */
export function initVoices() {
  if (!("speechSynthesis" in window)) return;
  const pick = () => {
    const voices = window.speechSynthesis.getVoices();
    if (voices.length === 0) return;
    voice =
      voices.find((v) => v.lang.toLowerCase().startsWith("zh")) ??
      voices.find((v) => v.default) ??
      voices[0];
  };
  pick();
  // 大多数 WebView 首次同步调用拿不到列表，要等这个事件
  window.speechSynthesis.addEventListener("voiceschanged", pick);
}

function speak(key: string, text: string) {
  if (!enabled || !("speechSynthesis" in window)) return;
  const now = Date.now();
  const last = lastSpoken.get(key) ?? 0;
  if (now - last < COOLDOWN_MS) return;
  lastSpoken.set(key, now);

  const utter = new SpeechSynthesisUtterance(text);
  if (voice) utter.voice = voice;
  utter.lang = voice?.lang ?? "zh-CN";
  utter.rate = 1.05;
  // 新提醒直接打断上一句，行情场景里最新的那句才重要
  window.speechSynthesis.cancel();
  window.speechSynthesis.speak(utter);
}

const EFFECT_SPEECH: Record<Effect, (snap: Snapshot) => string> = {
  limit_up: (s) => `${nameOfExtreme(s, "max")}涨停了`,
  limit_down: (s) => `${nameOfExtreme(s, "min")}跌停了`,
  surge: (s) => `${nameOfExtreme(s, "max")}在急拉`,
  plunge: (s) => `${nameOfExtreme(s, "min")}在跳水`,
};

/** 找涨得最多 / 跌得最狠的那只，播报时点名 */
function nameOfExtreme(snap: Snapshot, which: "max" | "min"): string {
  const live = snap.positions.filter((p) => !p.suspended);
  if (live.length === 0) return "持仓";
  const target = live.reduce((a, b) => {
    if (which === "max") return a.change_pct >= b.change_pct ? a : b;
    return a.change_pct <= b.change_pct ? a : b;
  });
  return target.name;
}

/** 新触发的特效 -> 播报 */
export function announceEffects(fresh: Effect[], snap: Snapshot) {
  for (const effect of fresh) {
    speak(effect, EFFECT_SPEECH[effect](snap));
  }
}

/** 开盘 / 收盘的一句提示 */
export function announceSession(snap: Snapshot, previous: Snapshot | null) {
  if (!previous || previous.session === snap.session) return;
  if (snap.session === "open" && previous.session !== "lunch_break") {
    speak("session-open", "开盘了");
  } else if (snap.session === "closed" && previous.session === "open") {
    const pnl = snap.total_pnl_pct;
    speak(
      "session-closed",
      pnl === null
        ? "收盘了"
        : `收盘了，持仓${pnl >= 0 ? "浮盈" : "浮亏"}${Math.abs(pnl).toFixed(2)}%`,
    );
  }
}
