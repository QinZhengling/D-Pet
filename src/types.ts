// 与 Rust 侧 mood.rs / quote/mod.rs 的 serde 结构一一对应
export type Mood =
  | "ecstatic"
  | "happy"
  | "smile"
  | "calm"
  | "worried"
  | "sad"
  | "crash"
  | "sleeping"
  | "no_data";

export type Effect = "surge" | "plunge" | "limit_up" | "limit_down";

export type SessionKind =
  | "pre_open"
  | "open"
  | "lunch_break"
  | "closed"
  | "holiday";

export interface Position {
  code: string;
  name: string;
  price: number;
  change_pct: number;
  change_amt: number;
  amount: number;
  suspended: boolean;
  is_holding: boolean;
  cost_price: number | null;
  shares: number | null;
  pnl_pct: number | null;
  pnl_amt: number | null;
}

export interface Snapshot {
  mood: Mood;
  mood_label: string;
  effects: Effect[];
  driver_pct: number;
  driver_code: string | null;
  driver_name: string | null;
  positions: Position[];
  total_pnl_amt: number | null;
  total_pnl_pct: number | null;
  session: SessionKind;
  session_label: string;
  source: "eastmoney" | "sina";
  degraded: boolean;
  error: string | null;
  updated_at: number;
  updated_at_label: string;
}

/** Rust 侧 poller.rs 里定义的事件名 */
export const SNAPSHOT_EVENT = "quotes://snapshot";
export const CLICK_THROUGH_EVENT = "pet://click-through";
export const SPEECH_EVENT = "pet://speech";
