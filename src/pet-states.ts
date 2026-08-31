import type { Effect, Mood } from "./types";

/**
 * 情绪 -> 内置 SVG 表现的映射表。
 *
 * 这里只描述「没有素材时」内置小猫怎么动。真实角色包用 GIF/PNG，
 * 情绪到动作的映射写在各自的 pack.json 里，见 character.ts。
 */
export interface MoodMeta {
  /** 加在宠物根节点上的 CSS class，驱动内置动画 */
  cls: string;
  /** 中文档位名，用于 tooltip */
  label: string;
  /** 该情绪推荐的角色包动作名，角色包没显式声明时作为兜底提示 */
  sprite: string;
  /** 一轮动画的时长（毫秒），仅内置 SVG 使用 */
  duration: number;
}

export const MOOD_META: Record<Mood, MoodMeta> = {
  ecstatic: { cls: "mood-ecstatic", label: "狂喜", sprite: "ecstatic", duration: 700 },
  happy: { cls: "mood-happy", label: "开心", sprite: "happy", duration: 900 },
  smile: { cls: "mood-smile", label: "微笑", sprite: "smile", duration: 1600 },
  calm: { cls: "mood-calm", label: "平静", sprite: "calm", duration: 2600 },
  worried: { cls: "mood-worried", label: "不安", sprite: "worried", duration: 1400 },
  sad: { cls: "mood-sad", label: "沮丧", sprite: "sad", duration: 2000 },
  crash: { cls: "mood-crash", label: "崩溃", sprite: "crash", duration: 2400 },
  sleeping: { cls: "mood-sleeping", label: "休息中", sprite: "sleeping", duration: 3200 },
  no_data: { cls: "mood-nodata", label: "数据异常", sprite: "nodata", duration: 1200 },
};

/** 叠加特效 -> 冒泡提示的文案与配色 */
export const EFFECT_META: Record<Effect, { text: string; cls: string }> = {
  surge: { text: "急拉!", cls: "fx-up" },
  plunge: { text: "跳水!", cls: "fx-down" },
  limit_up: { text: "涨停!", cls: "fx-up" },
  limit_down: { text: "跌停!", cls: "fx-down" },
};

/**
 * 涨跌幅 -> 情绪档位。
 *
 * 正常链路里档位由 Rust 侧按 watchlist.json 的阈值算好，前端不需要再判一次；
 * 这里保留一份默认阈值的实现，用于离线预览（preview.html 之类）和单元自测。
 */
export function pctToMood(pct: number): Mood {
  if (pct >= 7) return "ecstatic";
  if (pct >= 3) return "happy";
  if (pct >= 0.5) return "smile";
  if (pct > -0.5) return "calm";
  if (pct > -3) return "worried";
  if (pct > -7) return "sad";
  return "crash";
}

/** A股习惯：红涨绿跌 */
export function pctColorClass(pct: number): string {
  if (pct > 0) return "up";
  if (pct < 0) return "down";
  return "flat";
}

export function formatPct(pct: number): string {
  const sign = pct > 0 ? "+" : "";
  return `${sign}${pct.toFixed(2)}%`;
}

export function formatPrice(price: number): string {
  // A股行情统一 2 位小数；场内基金的 3 位小数在这里做了取舍，够看盘用
  return price.toFixed(2);
}

export function formatAmount(amount: number): string {
  if (amount >= 1e8) return `${(amount / 1e8).toFixed(2)}亿`;
  if (amount >= 1e4) return `${(amount / 1e4).toFixed(1)}万`;
  return amount.toFixed(0);
}

export function formatMoney(v: number): string {
  const sign = v > 0 ? "+" : v < 0 ? "-" : "";
  const abs = Math.abs(v);
  if (abs >= 1e4) return `${sign}${(abs / 1e4).toFixed(2)}万`;
  return `${sign}${abs.toFixed(0)}`;
}
