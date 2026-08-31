import { invoke } from "@tauri-apps/api/core";
import type { Mood } from "./types";

/** 与 Rust 侧 character.rs 的 CharacterManifest / CharacterPack 对应 */
export interface BehaviorSpec {
  random_states: string[];
  interval_ms: [number, number];
  duration_ms: number;
  wander_interval_ms: [number, number] | null;
  move_state: string | null;
}

export interface CharacterPack {
  id: string;
  name: string;
  author: string | null;
  version: string | null;
  size: [number, number];
  states: Record<string, string>;
  moods: Record<string, string>;
  behaviors: BehaviorSpec;
  builtin: boolean;
  dir: string;
}

export interface CharacterSummary {
  id: string;
  name: string;
  author: string | null;
  builtin: boolean;
  state_count: number;
}

export const CHARACTER_EVENT = "pet://character";

/**
 * 情绪 -> 动作的**兜底**链。
 *
 * 角色包可以在 pack.json 的 `moods` 里显式指定；没指定时按这里的优先级找第一个
 * 该角色真有的动作。这样一个只画了 idle / happy / boring 三个动作的角色包也能用，
 * 不需要为九种情绪都出图。
 */
const MOOD_FALLBACK: Record<Mood, string[]> = {
  ecstatic: ["ecstatic", "jumping", "dance", "happy", "play", "idle"],
  happy: ["happy", "jumping", "play", "idle"],
  smile: ["smile", "happy", "idle"],
  calm: ["calm", "idle"],
  worried: ["worried", "boring", "idle"],
  sad: ["sad", "boring", "idle"],
  crash: ["crash", "dead", "sleep", "boring", "idle"],
  sleeping: ["sleeping", "sleep", "boring", "idle"],
  no_data: ["nodata", "boring", "idle"],
};

/** 行为动作也走同样的兜底逻辑 */
const BEHAVIOR_FALLBACK: Record<string, string[]> = {
  moving: ["moving", "walk", "run", "idle"],
  wave: ["wave", "hello", "happy", "idle"],
  play: ["play", "jumping", "happy", "idle"],
  drag: ["drag", "jumping", "moving", "idle"],
};

/** data URL 缓存：同一个动作只读一次盘 */
const assetCache = new Map<string, string>();

export async function loadPack(): Promise<CharacterPack> {
  return invoke<CharacterPack>("get_character");
}

export async function listPacks(): Promise<CharacterSummary[]> {
  return invoke<CharacterSummary[]>("list_characters");
}

export async function switchPack(id: string): Promise<CharacterPack> {
  return invoke<CharacterPack>("set_character", { id });
}

/**
 * 把情绪解析成这个角色包真实存在的动作名。
 * 返回 null 表示这个角色没有任何可用素材（走内置 SVG）。
 */
export function resolveMoodState(pack: CharacterPack, mood: Mood): string | null {
  return resolveState(pack, pack.moods[mood], MOOD_FALLBACK[mood]);
}

/** 把行为动作（漫游、招手等）解析成角色包里真实存在的动作名 */
export function resolveBehaviorState(pack: CharacterPack, name: string): string | null {
  return resolveState(pack, pack.moods[name], BEHAVIOR_FALLBACK[name] ?? [name, "idle"]);
}

function resolveState(
  pack: CharacterPack,
  explicit: string | undefined,
  fallbacks: string[],
): string | null {
  const available = Object.keys(pack.states);
  if (available.length === 0) return null;
  if (explicit && explicit in pack.states) return explicit;
  for (const candidate of fallbacks) {
    if (candidate in pack.states) return candidate;
  }
  // 兜底链全都没命中：宁可播个不那么贴切的动作，也别不显示
  return available.includes("idle") ? "idle" : available[0];
}

/**
 * 这个动作是不是不会动的静态图。
 *
 * 按扩展名判断：png / jpg 不含动画，前端会给它叠一层 CSS 待机动效，
 * 免得整只宠物僵在那里。APNG 请存成 `.apng`，否则会被当成静态图多叠一层动。
 */
const STILL_EXT = /\.(png|jpe?g)$/i;

export function isStillImage(pack: CharacterPack, state: string): boolean {
  const file = pack.states[state];
  return file !== undefined && STILL_EXT.test(file);
}

/** 取动作图片的 data URL；失败返回 null，由调用方决定怎么降级 */
export async function getStateImage(packId: string, state: string): Promise<string | null> {
  const key = `${packId}::${state}`;
  const cached = assetCache.get(key);
  if (cached) return cached;
  try {
    const url = await invoke<string>("get_character_asset", { id: packId, state });
    assetCache.set(key, url);
    return url;
  } catch (e) {
    console.warn(`加载动作 ${state} 失败`, e);
    return null;
  }
}

/** 换角色时清掉旧角色的缓存，避免长期占内存 */
export function clearAssetCache(packId?: string) {
  if (!packId) {
    assetCache.clear();
    return;
  }
  for (const key of [...assetCache.keys()]) {
    if (key.startsWith(`${packId}::`)) assetCache.delete(key);
  }
}

/** 预加载一个角色包的全部动作，避免第一次切换时闪一下 */
export async function preload(pack: CharacterPack): Promise<void> {
  if (pack.builtin) return;
  await Promise.all(Object.keys(pack.states).map((s) => getStateImage(pack.id, s)));
}
