import * as React from "react";
import { createPortal } from "react-dom";

import { AnimatePresence, motion } from "motion/react";
import { create } from "zustand";

export type ZoomRect = { left: number; top: number; width: number; height: number };

/** 放大中跟着一起变大的图标 */
export type ZoomIcon = React.ComponentType<{ className?: string }> | null;

type ZoomSession = {
  id: number;
  /** open = 从图标矩形放大盖屏；close = 全屏缩回图标矩形 */
  kind: "open" | "close";
  color: string;
  icon: ZoomIcon;
  rect: ZoomRect;
  /** 仅 close：rise = 灰块淡入中（等目标页重挂载实时重测落点）；shrink = 缩回已发射 */
  phase?: "rise" | "shrink";
  /** 仅 close：正在离开的页面路径（源页面据此做缩小退场，进入方不受牵连） */
  from?: string;
  /** 仅 close：目标页重挂载后按此选择器实测新落点 */
  armSelector?: string;
  /** 仅 close：arm 时落点不可见（如入口在已收起的抽屉里）——缩回改为向左划出屏幕 */
  armMissed?: boolean;
  /** 仅 close：落空时的退场风格；corner = 提速并朝左上角屏幕外滑走（快链用，更简洁） */
  missExit?: "corner";
  /** 仅 close：缩回段时长系数（>1 更慢更舒展，<1 更利落）。默认 1 */
  speed?: number;
};

/** 一次「打开」的记录：返回动画的落点与素材；to=打开时去的页面，armSelector=返回时在落点页实测的钩子 */
type ZoomOrigin = {
  rect: ZoomRect;
  color: string;
  icon: ZoomIcon;
  to: string;
  armSelector: string;
  /** 这次打开的源页面路径：返回动画的导航目标（快链直接跳深层页时是 "/"，从宫格打开是 "/settings"） */
  backTo: string;
  /** 打开时所在的 history idx：反放时按它精确回退，不在栈里留陈旧条目 */
  fromIdx: number;
  /** 落空退场风格（透传给 close 会话）：corner = 提速滑向左上角外 */
  missExit?: "corner";
};

/** react-router 写进 history.state 的条目索引（精确回退用；拿不到记 -1，反放走 push 兜底） */
function historyIdx(): number {
  const s = window.history.state as { idx?: number } | null;
  return typeof s?.idx === "number" ? s.idx : -1;
}

// —— 打开帧谱：K1 展开 0-270 → K2 切页 271-310 → K3 淡出 311-450 ——
const OPEN_MS = 270;
const NAV_MS = 285;
const OPEN_DISSOLVE_AT = 310;
const OPEN_DISSOLVE_MS = 140;

// —— 关闭帧谱：K0 子页缩走 0-100 → K1 灰块淡入 100-260 → K2A 快冲 160ms → K2B 匀减速滑行 300ms ——
const CLOSE_PRE_MS = 100;
const CLOSE_RISE_MS = 160;
const CLOSE_K2A_MS = 160;
const CLOSE_K2B_MS = 300;
// 匀减速的几何配平：出闸速度 v0 = shareA/T_A，K2B 速度线性降到 0 需 v0·T_B/2 = shareB，
// 解得 shareA = 2T_A/(2T_A+T_B) ≈ 0.516 —— 全程速度连续、末端恰好停住，无顿挫。
const CLOSE_K2_TRAVEL = (2 * CLOSE_K2A_MS) / (2 * CLOSE_K2A_MS + CLOSE_K2B_MS);
const CLOSE_SHRINK_MS = CLOSE_K2A_MS + CLOSE_K2B_MS;
const FADE_MS = 60; // 落位后收尾淡出

const OPEN_EASE = [0.5, 1, 0.89, 1] as const; // quad-out：展开全程可见地滑，慢慢贴屏
const K2A_EASE = [0.42, 0, 1, 1] as const; // ease-in：起势加速，终点恰好以「本段均速」出闸
// K2B：匀减速 = 速度沿时间线性递减，位移是精确抛物线 p(u) = u(2−u)。
// 相比反比例曲线，它的降速均匀铺满整段：肉眼是「一路稳稳地慢下来」，
// 而不是「急刹后蠕行」。系数由上面的配平保证与 K2A 出闸速度无缝衔接。
const K2B_EASE = (u: number) => u * (2 - u);
/** cubic-bezier 手工采样（与 CSS [x1,y1,x2,y2] 同曲线）：二分法由 x 解出 t 再取 y；供 rAF 段手动插值用 */
function cubicBezier(x1: number, y1: number, x2: number, y2: number) {
  return (u: number) => {
    if (u <= 0) return 0;
    if (u >= 1) return 1;
    let lo = 0;
    let hi = 1;
    let t = u;
    for (let i = 0; i < 24; i++) {
      const x = 3 * (1 - t) * (1 - t) * t * x1 + 3 * (1 - t) * t * t * x2 + t * t * t;
      if (Math.abs(x - u) < 1e-4) break;
      if (x < u) lo = t;
      else hi = t;
      t = (lo + hi) / 2;
    }
    return 3 * (1 - t) * (1 - t) * t * y1 + 3 * (1 - t) * t * t * y2 + t * t * t;
  };
}
const K2A_EASE_FN = cubicBezier(0.42, 0, 1, 1);
const ICON_MAX_SCALE = 8; // 图标跟随灰块的最大放大倍数（16px → 128px 英雄尺寸）

/** 转场色块统一颜色：图标按钮那种灰（foreground/10 压在背景上的等效实色，放大后不透底） */
export const ZOOM_BLOCK_COLOR = "color-mix(in oklab, var(--foreground) 10%, var(--background))";

let sessionId = 0;
let timers: number[] = [];

function clearTimers() {
  timers.forEach((id) => window.clearTimeout(id));
  timers = [];
}

const useZoomStore = create<{
  session: ZoomSession | null;
  /** 落点栈：每次「打开」压一条，返回键按当前路径弹对应那条 */
  origins: ZoomOrigin[];
}>(() => ({ session: null, origins: [] }));

/** 源页（宫格/主页/子页）据此在返回动画里先把整版内容缩小淡出，等灰块升起；只认自己那条关闭 */
export function useZoomClosing(from: string): boolean {
  return useZoomStore((state) => state.session?.kind === "close" && state.session.from === from);
}

/**
 * 「打开」：灰色块 + 图标从按钮矩形展开，盖满后切页，帧尾再淡出。
 * 同时把落点压栈，供该页的返回键做倒放动画（armSelector 留空默认宫格条目 a[href=to] 里的 [data-zoom-icon]）。
 */
export function openSettingsZoom(
  rect: ZoomRect,
  color: string,
  icon: ZoomIcon,
  to: string,
  navigate: (to: string) => void,
  /** 该 origin 的返回目的地：宫格条目是 "/settings"，主页快链直达深层页是 "/" */
  backTo = "/",
  armSelector = `a[href="${to}"] [data-zoom-icon]`,
  missExit?: "corner",
) {
  clearTimers();
  const origin: ZoomOrigin = {
    rect,
    color,
    icon,
    to,
    armSelector,
    backTo,
    fromIdx: historyIdx(),
    missExit,
  };
  useZoomStore.setState((state) => ({
    origins: [...state.origins, origin],
    session: { id: ++sessionId, kind: "open", rect, color, icon },
  }));
  timers.push(window.setTimeout(() => navigate(to), NAV_MS));
  timers.push(
    window.setTimeout(
      () => useZoomStore.setState({ session: null }),
      OPEN_DISSOLVE_AT + OPEN_DISSOLVE_MS + 10,
    ),
  );
}

/**
 * 返回键：源页先缩小淡出 → 灰块全屏淡入（期间切回目标页、目标页重挂载时实时重测落点）→ 缩回。
 * 按 from（当前路径）弹栈；没有对应记录（直接输 URL / 刷新进来 / 已被弹过）返回 false，调用方自己裸导航。
 */
export function closeSettingsZoom(
  navigate: (to: string) => void,
  from: string,
  speed?: number,
): boolean {
  const { origins } = useZoomStore.getState();
  let index = -1;
  for (let i = origins.length - 1; i >= 0; i--) {
    if (origins[i].to === from) {
      index = i;
      break;
    }
  }
  if (index === -1) return false;
  const origin = origins[index];
  // 缩回段快慢按落点页自动配平：宫格轻、arm 快 → 0.8 更利落；主页树重、挂载慢 → 1.05 更舒展
  const shrinkSpeed = speed ?? (origin.backTo === "/settings" ? 0.8 : 1.05);
  clearTimers();
  useZoomStore.setState((state) => ({
    origins: state.origins.filter((_, i) => i !== index),
    session: {
      id: ++sessionId,
      kind: "close",
      phase: "rise",
      from,
      speed: shrinkSpeed,
      armSelector: origin.armSelector,
      missExit: origin.missExit,
      rect: origin.rect,
      color: origin.color,
      icon: origin.icon,
    },
  }));
  // 灰块升满不透明时（源页已缩走看不见）再切路由，底下换页无感。
  // 优先精确回退：按（当前 idx − 本 origin 入栈 idx）退几步，恰好落回源页且不在栈里留
  // 陈旧条目（否则下一次系统返回会把陈旧页翻上来）；idx 拿不到/栈对不上才 push backTo 兜底。
  timers.push(
    window.setTimeout(
      () => {
        const delta = historyIdx() - origin.fromIdx;
        if (delta >= 1) window.history.go(-delta);
        else navigate(origin.backTo);
      },
      CLOSE_PRE_MS + CLOSE_RISE_MS - 10,
    ),
  );
  // 兜底：目标页挂载后应立刻 armZoomShrink 重测；万一没走到（选择器落空），用旧坐标强制发射缩回
  timers.push(window.setTimeout(() => armZoomShrink(), CLOSE_PRE_MS + CLOSE_RISE_MS + 120));
  timers.push(
    window.setTimeout(
      () => useZoomStore.setState({ session: null }),
      CLOSE_PRE_MS + CLOSE_RISE_MS + CLOSE_SHRINK_MS * shrinkSpeed + 120,
    ),
  );
  return true;
}

/**
 * 系统返回桥入口：当前路径有「打开」记录就播反放动画（内部自行导航），返回 true；
 * 动画进行中同样返回 true（吞掉这条返回，防双导航）；无记录返回 false（调用方回退 history/退出）。
 */
export function closeSettingsZoomIfRecorded(navigate: (to: string) => void, from: string): boolean {
  const { session, origins } = useZoomStore.getState();
  if (session) return true;
  if (!origins.some((o) => o.to === from)) return false;
  return closeSettingsZoom(navigate, from);
}

/**
 * 目标页（宫格/主页）在返回动画飞行中（重）挂载后调用：
 * 用 session.armSelector 实测落点元素的当前矩形并发射缩回段；选择器落空则沿用打开时的旧坐标。
 */
export function armZoomShrink() {
  const { session } = useZoomStore.getState();
  if (!session || session.kind !== "close" || session.phase !== "rise") return;
  // 同一 href 可能有多行命中（桌面右栏被 mob:hidden 藏进 DOM 仍参与 querySelector，
  // display:none 的元素 rect 全 0）——取第一个真实可见的，否则灰块会缩回左上角
  let rect: DOMRect | undefined;
  const selector = session.armSelector;
  if (selector) {
    for (const el of document.querySelectorAll(selector)) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        rect = r;
        break;
      }
    }
  }
  const missed = !rect;
  // corner 风格（快链）：落空退场提速近半——朝左上角滑走本来就该干脆利落
  const speed =
    missed && session.missExit === "corner" ? (session.speed ?? 1) * 0.55 : session.speed;
  useZoomStore.setState({
    session: {
      ...session,
      phase: "shrink",
      // 落点全不可见（入口多半在收起的抽屉里）：标记 armMissed，缩回段改向左划出
      armMissed: missed,
      ...(speed !== undefined ? { speed } : {}),
      ...(rect
        ? { rect: { left: rect.left, top: rect.top, width: rect.width, height: rect.height } }
        : {}),
    },
  });
}

/** 全局色块覆盖层：挂在根布局、portal 到 body，跨路由切换不卸载 */
export function SettingsZoomHost() {
  const session = useZoomStore((state) => state.session);
  const [mounted, setMounted] = React.useState(false);
  const overlayRef = React.useRef<HTMLDivElement>(null);

  // prerender/SSR 阶段没有 document，挂到客户端后再渲染
  React.useEffect(() => setMounted(true), []);

  // 缩回段改 rAF 逐帧手动插值：每帧重测落点图标的当前矩形，动画途中用户滚动宫格
  // 落点跟着走，不再跑偏。缓动曲线原封不动（K2A 加速收 CLOSE_K2_TRAVEL 行程 + K2B
  // 匀减速滑完），只是目标矩形从「rise 时一次测死」换成「实时」；每帧一次
  // getBoundingClientRect + 四次 style 写入，比关键帧动画每帧改四个属性的开销只小不大。
  const shrinking = session?.kind === "close" && session.phase === "shrink";
  React.useEffect(() => {
    if (!shrinking || !session || session.kind !== "close") return;
    const el = overlayRef.current;
    if (!el) return;
    const speed = session.speed ?? 1;
    const tA = CLOSE_K2A_MS * speed;
    const tB = CLOSE_SHRINK_MS * speed - tA;
    const selector = session.armSelector;
    // 落点不可见（入口在收起的抽屉里）：不重测，目标矩形换成「同宽同高、水平滑出左屏外」
    const missed = session.armMissed === true;
    // 初始落点 = rise 时 armZoomShrink 测的；此后每帧尽力重测，某帧测不到就沿用上一帧
    let box = {
      left: session.rect.left,
      top: session.rect.top,
      width: session.rect.width,
      height: session.rect.height,
    };
    const start = performance.now();
    let raf = 0;
    const fullAt = () => ({
      left: -2,
      top: -2,
      width: window.innerWidth + 4,
      height: window.innerHeight + 4,
    });
    // 先无条件写一帧起始几何（全屏位）：rise 阶段 framer 内联过位置样式，切到 shrink
    // 后不再管理它们，这里接管起点，杜绝第一帧前的残留位跳变
    {
      const f = fullAt();
      el.style.left = `${f.left}px`;
      el.style.top = `${f.top}px`;
      el.style.width = `${f.width}px`;
      el.style.height = `${f.height}px`;
    }
    const step = (now: number) => {
      const full = fullAt();
      if (!missed && selector) {
        for (const cand of document.querySelectorAll(selector)) {
          const r = cand.getBoundingClientRect();
          if (r.width > 0 && r.height > 0) {
            box = { left: r.left, top: r.top, width: r.width, height: r.height };
            break;
          }
        }
      }
      // armMissed：对着空气缩回很怪，改成划出屏幕（入口所在抽屉的方向）；
      // corner 风格则朝左上角外滑走，配合提速干脆离场
      const target = missed
        ? session.missExit === "corner"
          ? { left: -box.width - 8, top: -box.height - 8, width: box.width, height: box.height }
          : { left: -box.width - 8, top: box.top, width: box.width, height: box.height }
        : box;
      const elapsed = now - start;
      const p =
        elapsed <= tA
          ? CLOSE_K2_TRAVEL * K2A_EASE_FN(elapsed / tA)
          : CLOSE_K2_TRAVEL + (1 - CLOSE_K2_TRAVEL) * K2B_EASE(Math.min(1, (elapsed - tA) / tB));
      const at = (a: number, b: number) => a + (b - a) * p;
      el.style.left = `${at(full.left, target.left)}px`;
      el.style.top = `${at(full.top, target.top)}px`;
      el.style.width = `${at(full.width, target.width)}px`;
      el.style.height = `${at(full.height, target.height)}px`;
      if (elapsed < CLOSE_SHRINK_MS * speed) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [shrinking, session]);

  if (!mounted || !session || typeof document === "undefined") return null;

  const full = { left: -2, top: -2, width: window.innerWidth + 4, height: window.innerHeight + 4 };
  const box = {
    left: session.rect.left,
    top: session.rect.top,
    width: session.rect.width,
    height: session.rect.height,
  };
  const open = session.kind === "open";
  const Icon = session.icon;

  // 图标缩放的 K2A/K2B 中转值（scale 与位置无关，无需实时重测）
  const mix = (a: number, b: number) => a + (b - a) * CLOSE_K2_TRAVEL;
  // close 分两段飞：rise 阶段全屏淡入（宫格在底下挂载、重测落点），shrink 阶段由
  // 上方 rAF 循环逐帧向「实时重测的图标矩形」收
  const rising = !open && session.phase === "rise";
  const posTransition = {
    duration: (CLOSE_SHRINK_MS * (session.speed ?? 1)) / 1000, // 每程可微调快慢，K2A/K2B 配比不变
    ease: [K2A_EASE, K2B_EASE] as unknown as [typeof K2A_EASE, typeof K2B_EASE], // 逐段缓动
    times: [0, CLOSE_K2A_MS / CLOSE_SHRINK_MS, 1],
  };

  return createPortal(
    <AnimatePresence>
      <motion.div
        key={session.id}
        ref={overlayRef}
        className="fixed z-[120] flex items-center justify-center overflow-hidden rounded-[2px]"
        style={{ backgroundColor: session.color }}
        initial={open ? { ...box, opacity: 1 } : { ...full, opacity: 0 }}
        animate={
          open
            ? { ...full, opacity: 0 }
            : rising
              ? { ...full, opacity: 1 }
              : // shrink：left/top/width/height 由 rAF 循环直接写 style，framer 只保持 opacity
                { opacity: 1 }
        }
        exit={{ opacity: 0, transition: { duration: FADE_MS / 1000 } }}
        transition={
          open
            ? {
                // K1 展开快，帧尾 K3 才淡出：帧间速度差就是「不匀速」
                default: { duration: OPEN_MS / 1000, ease: OPEN_EASE },
                opacity: {
                  delay: OPEN_DISSOLVE_AT / 1000,
                  duration: OPEN_DISSOLVE_MS / 1000,
                  ease: "easeOut",
                },
              }
            : rising
              ? {
                  // K1 灰块淡入（K0 子页缩走由页面侧负责），位置钉死全屏等重测
                  default: { duration: 0 },
                  opacity: {
                    duration: CLOSE_RISE_MS / 1000,
                    ease: "easeOut",
                    delay: CLOSE_PRE_MS / 1000,
                  },
                }
              : { opacity: { duration: 0 } }
        }
      >
        {Icon && (
          // SVG 图标与块同步：打开随块放大；关闭 rise 阶段钉在 8x，shrink 阶段走同样的两段缓动落回 1x
          <motion.span
            className="flex size-4 items-center justify-center text-foreground"
            initial={{ scale: open ? 1 : ICON_MAX_SCALE, opacity: 1 }}
            animate={
              open
                ? { scale: ICON_MAX_SCALE, opacity: 1 }
                : rising
                  ? { scale: ICON_MAX_SCALE, opacity: 1 }
                  : { scale: [ICON_MAX_SCALE, mix(ICON_MAX_SCALE, 1), 1], opacity: 1 }
            }
            transition={
              open
                ? { duration: OPEN_MS / 1000, ease: OPEN_EASE }
                : rising
                  ? { duration: 0 }
                  : posTransition
            }
          >
            <Icon className="size-4" />
          </motion.span>
        )}
      </motion.div>
    </AnimatePresence>,
    document.body,
  );
}
