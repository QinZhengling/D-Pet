import { PhysicalPosition, currentMonitor } from "@tauri-apps/api/window";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { CharacterPack } from "./character";

/**
 * 行为引擎：让宠物「活着」——待机时会自己做小动作、偶尔溜达，被拖起来扔出去会
 * 受重力、空气阻力和地面弹跳。
 *
 * 物理与调度的参数取自 FlyingSnowVelvet-Aemeath（Apache-2.0，见 lib/core/physics.py
 * 与 config/config_animation.py），按本项目的窗口坐标体系重新实现。
 */

const appWindow = getCurrentWindow();

/** 拖拽判定阈值（像素）：小于这个距离算点击，不算拖动 */
export const DRAG_THRESHOLD = 5;

const PHYSICS = {
  /** 每帧重力加速度（像素/帧²，@60fps） */
  gravity: 1.1,
  /** 每帧保留的速度比例，0.95 = 每帧损失 5% */
  airResistance: 0.95,
  /** 抛掷速度上限，防止甩得太狠飞出屏幕 */
  maxThrow: 42,
  /** 落地后垂直速度保留比例 */
  bounceVyRetain: 0.45,
  /** 落地后水平速度保留比例（摩擦） */
  bounceVxRetain: 0.7,
  /** 最多弹几次就停下 */
  maxBounces: 5,
  /** 低于这个速度视为静止 */
  minVelocity: 0.6,
  /** 地面位置（占屏幕高度的比例） */
  groundYPct: 0.9,
};

interface Bounds {
  left: number;
  top: number;
  right: number;
  bottom: number;
  ground: number;
}

/** 宠物当前该播哪个动作，由 BehaviorEngine 通知外部去渲染 */
export type BehaviorState =
  | { kind: "mood" }
  | { kind: "action"; name: string };

export interface BehaviorHooks {
  /** 请求切到某个行为动作；kind=mood 表示交还给情绪状态机 */
  onState: (state: BehaviorState) => void;
  /** 宠物水平朝向变化（true = 朝左） */
  onFlip?: (facingLeft: boolean) => void;
}

export class BehaviorEngine {
  private pack: CharacterPack;
  private hooks: BehaviorHooks;

  private bounds: Bounds | null = null;

  private behaviorTimer: number | null = null;
  private wanderTimer: number | null = null;
  private actionTimer: number | null = null;
  private rafId: number | null = null;

  /** 用户正在拖动 / 物理飞行中：这两种状态下不触发自动行为 */
  private busy = false;
  private enabled = true;

  // 物理状态
  private x = 0;
  private y = 0;
  private vx = 0;
  private vy = 0;
  private bounces = 0;

  // 漫游状态
  private wanderTargetX: number | null = null;

  constructor(pack: CharacterPack, hooks: BehaviorHooks) {
    this.pack = pack;
    this.hooks = hooks;
  }

  async start() {
    await this.refreshBounds();
    this.scheduleBehavior();
    this.scheduleWander();
  }

  stop() {
    this.clearTimer("behaviorTimer");
    this.clearTimer("wanderTimer");
    this.clearTimer("actionTimer");
    if (this.rafId !== null) cancelAnimationFrame(this.rafId);
    this.rafId = null;
  }

  /** 换角色时重挂：行为列表和动作名都变了 */
  async setPack(pack: CharacterPack) {
    this.pack = pack;
    this.stop();
    await this.start();
  }

  /** 鼠标穿透期间停掉自动行为，免得宠物自己跑到别处还点不到 */
  setEnabled(enabled: boolean) {
    this.enabled = enabled;
    if (!enabled) {
      this.stop();
      this.hooks.onState({ kind: "mood" });
    } else {
      void this.start();
    }
  }

  private clearTimer(key: "behaviorTimer" | "wanderTimer" | "actionTimer") {
    const id = this[key];
    if (id !== null) {
      clearTimeout(id);
      this[key] = null;
    }
  }

  private async refreshBounds() {
    try {
      const monitor = await currentMonitor();
      if (!monitor) return;
      const size = await appWindow.outerSize();
      this.bounds = {
        left: monitor.position.x,
        top: monitor.position.y,
        right: monitor.position.x + monitor.size.width - size.width,
        bottom: monitor.position.y + monitor.size.height - size.height,
        ground:
          monitor.position.y + monitor.size.height * PHYSICS.groundYPct - size.height,
      };
    } catch (e) {
      console.warn("获取屏幕信息失败，物理效果降级", e);
    }
  }

  // ---------- 自动行为 ----------

  private scheduleBehavior() {
    const [lo, hi] = this.pack.behaviors.interval_ms;
    const delay = randInt(lo, hi);
    this.behaviorTimer = window.setTimeout(() => {
      this.triggerBehavior();
      this.scheduleBehavior();
    }, delay);
  }

  private triggerBehavior() {
    if (!this.enabled || this.busy) return;
    const pool = this.pack.behaviors.random_states;
    if (pool.length === 0) return;
    const name = pool[Math.floor(Math.random() * pool.length)];
    this.playAction(name, this.pack.behaviors.duration_ms);
  }

  /** 播一个动作，到点自动交还给情绪状态机 */
  private playAction(name: string, durationMs: number) {
    this.clearTimer("actionTimer");
    this.hooks.onState({ kind: "action", name });
    this.actionTimer = window.setTimeout(() => {
      this.actionTimer = null;
      if (!this.busy) this.hooks.onState({ kind: "mood" });
    }, durationMs);
  }

  // ---------- 漫游 ----------

  private scheduleWander() {
    const range = this.pack.behaviors.wander_interval_ms;
    if (!range) return;
    const delay = randInt(range[0], range[1]);
    this.wanderTimer = window.setTimeout(() => {
      void this.triggerWander();
      this.scheduleWander();
    }, delay);
  }

  private async triggerWander() {
    if (!this.enabled || this.busy || !this.bounds) return;
    const pos = await appWindow.outerPosition();
    // 在当前位置左右各 40% 屏宽的范围里挑个目标，别一次横穿整个屏幕
    const span = (this.bounds.right - this.bounds.left) * 0.4;
    const target = clamp(
      pos.x + (Math.random() * 2 - 1) * span,
      this.bounds.left,
      this.bounds.right,
    );
    if (Math.abs(target - pos.x) < 40) return;

    this.wanderTargetX = target;
    this.hooks.onFlip?.(target < pos.x);
    const moveState = this.pack.behaviors.move_state ?? "moving";
    this.hooks.onState({ kind: "action", name: moveState });
    this.busy = true;
    this.x = pos.x;
    this.y = pos.y;
    this.startLoop(() => this.stepWander());
  }

  private stepWander(): boolean {
    if (this.wanderTargetX === null) return false;
    const dx = this.wanderTargetX - this.x;
    const dist = Math.abs(dx);
    if (dist < 2) {
      this.wanderTargetX = null;
      return false;
    }
    // 靠近目标时减速，走起来不那么机械
    const speed = Math.min(5, Math.max(1.2, dist / 24));
    this.x += Math.sign(dx) * speed;
    return true;
  }

  // ---------- 拖拽与抛掷 ----------

  /** 用户按下并开始拖动：接管物理，停掉自动行为 */
  beginDrag() {
    this.busy = true;
    this.wanderTargetX = null;
    this.clearTimer("actionTimer");
    if (this.rafId !== null) cancelAnimationFrame(this.rafId);
    this.rafId = null;
  }

  /**
   * 松手：按拖动末速度抛出去。
   * vx/vy 单位是像素/帧（调用方按最近两帧的位移算）。
   */
  async endDrag(vx: number, vy: number) {
    await this.refreshBounds();
    const pos = await appWindow.outerPosition();
    this.x = pos.x;
    this.y = pos.y;
    this.vx = clamp(vx, -PHYSICS.maxThrow, PHYSICS.maxThrow);
    this.vy = clamp(vy, -PHYSICS.maxThrow, PHYSICS.maxThrow);
    this.bounces = 0;

    if (Math.abs(this.vx) < PHYSICS.minVelocity && Math.abs(this.vy) < PHYSICS.minVelocity) {
      // 轻轻放下：不抛，直接落地
      this.vx = 0;
      this.vy = 0;
    }
    this.hooks.onFlip?.(this.vx < 0);
    this.startLoop(() => this.stepPhysics());
  }

  private stepPhysics(): boolean {
    if (!this.bounds) return false;

    this.vy += PHYSICS.gravity;
    this.vx *= PHYSICS.airResistance;
    this.x += this.vx;
    this.y += this.vy;

    // 撞左右墙反弹
    if (this.x <= this.bounds.left) {
      this.x = this.bounds.left;
      this.vx = Math.abs(this.vx) * PHYSICS.bounceVxRetain;
      this.hooks.onFlip?.(false);
    } else if (this.x >= this.bounds.right) {
      this.x = this.bounds.right;
      this.vx = -Math.abs(this.vx) * PHYSICS.bounceVxRetain;
      this.hooks.onFlip?.(true);
    }

    // 落地
    if (this.y >= this.bounds.ground) {
      this.y = this.bounds.ground;
      this.vy = -Math.abs(this.vy) * PHYSICS.bounceVyRetain;
      this.vx *= PHYSICS.bounceVxRetain;
      this.bounces += 1;
      if (Math.abs(this.vy) < PHYSICS.minVelocity * 3 || this.bounces >= PHYSICS.maxBounces) {
        this.vy = 0;
        this.vx = 0;
        return false;
      }
    }

    return Math.abs(this.vx) > PHYSICS.minVelocity || Math.abs(this.vy) > PHYSICS.minVelocity;
  }

  /** 统一的 rAF 驱动：step 返回 false 就收尾，把状态交还给情绪机 */
  private startLoop(step: () => boolean) {
    if (this.rafId !== null) cancelAnimationFrame(this.rafId);
    const tick = () => {
      const alive = step();
      void appWindow.setPosition(new PhysicalPosition(Math.round(this.x), Math.round(this.y)));
      if (alive) {
        this.rafId = requestAnimationFrame(tick);
      } else {
        this.rafId = null;
        this.busy = false;
        this.hooks.onState({ kind: "mood" });
      }
    };
    this.rafId = requestAnimationFrame(tick);
  }
}

function randInt(lo: number, hi: number): number {
  if (hi <= lo) return lo;
  return lo + Math.floor(Math.random() * (hi - lo));
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(Math.max(v, lo), hi);
}
