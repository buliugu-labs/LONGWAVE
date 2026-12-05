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
};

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
const ICON_MAX_SCALE = 8; // 图标跟随灰块的最大放大倍数（16px → 128px 英雄尺寸）

let sessionId = 0;
let timers: number[] = [];

function clearTimers() {
  timers.forEach((id) => window.clearTimeout(id));
  timers = [];
}

const useZoomStore = create<{
  session: ZoomSession | null;
  /** 最后一次从宫格条目点开的图标信息，供返回键缩回用；vw/vh 是记录时的视口尺寸 */
  origin: { rect: ZoomRect; color: string; icon: ZoomIcon; vw: number; vh: number } | null;
}>(() => ({ session: null, origin: null }));

/** 子页外壳据此先把整版内容缩小淡出，等灰块升起 */
export function useZoomClosing(): boolean {
  return useZoomStore((state) => state.session?.kind === "close");
}

/** 宫格条目点击：灰色块 + 图标从按钮矩形展开，盖满后切页，帧尾再淡出 */
export function openSettingsZoom(
  rect: ZoomRect,
  color: string,
  icon: ZoomIcon,
  navigate: () => void,
) {
  clearTimers();
  useZoomStore.setState({
    origin: { rect, color, icon, vw: window.innerWidth, vh: window.innerHeight },
  });
  useZoomStore.setState({ session: { id: ++sessionId, kind: "open", rect, color, icon } });
  timers.push(window.setTimeout(navigate, NAV_MS));
  timers.push(
    window.setTimeout(() => useZoomStore.setState({ session: null }), OPEN_DISSOLVE_AT + OPEN_DISSOLVE_MS + 10),
  );
}

/**
 * 子页返回键：子页先缩小淡出 → 灰块全屏淡入 → 80% 行程加速 + 20% 行程滑行缩回宫格图标。
 * 没有记录 origin（直接输 URL / 刷新进来）时返回 false，调用方自己裸导航。
 */
export function closeSettingsZoom(navigate: () => void): boolean {
  const origin = useZoomStore.getState().origin;
  if (!origin) return false;
  // 打开期间用户调过窗口大小 → 记录的图标位置已失效，缩回会飞歪，放弃动画裸导航
  if (origin.vw !== window.innerWidth || origin.vh !== window.innerHeight) return false;
  clearTimers();
  useZoomStore.setState({
    session: { id: ++sessionId, kind: "close", rect: origin.rect, color: origin.color, icon: origin.icon },
  });
  // 灰块升满不透明时（子页已缩走看不见）再切路由，底下换页无感
  timers.push(window.setTimeout(navigate, CLOSE_PRE_MS + CLOSE_RISE_MS - 10));
  timers.push(
    window.setTimeout(() => useZoomStore.setState({ session: null }), CLOSE_PRE_MS + CLOSE_RISE_MS + CLOSE_SHRINK_MS + 10),
  );
  return true;
}

/** 能否做「缩回宫格」的返回动画 */
export function hasSettingsZoomOrigin(): boolean {
  return useZoomStore.getState().origin !== null;
}

/** 全局色块覆盖层：挂在根布局、portal 到 body，跨路由切换不卸载 */
export function SettingsZoomHost() {
  const session = useZoomStore((state) => state.session);
  const [mounted, setMounted] = React.useState(false);

  // prerender/SSR 阶段没有 document，挂到客户端后再渲染
  React.useEffect(() => setMounted(true), []);

  if (!mounted || !session || typeof document === "undefined") return null;

  const full = { left: -2, top: -2, width: window.innerWidth + 4, height: window.innerHeight + 4 };
  const box = { left: session.rect.left, top: session.rect.top, width: session.rect.width, height: session.rect.height };
  const open = session.kind === "open";
  const Icon = session.icon;

  // K2A/K2B 中转点：K2A 收完 CLOSE_K2_TRAVEL 行程处的几何值；keyframe times 精确卡衔接时刻
  const mix = (a: number, b: number) => a + (b - a) * CLOSE_K2_TRAVEL;
  const mid = {
    left: mix(full.left, box.left),
    top: mix(full.top, box.top),
    width: mix(full.width, box.width),
    height: mix(full.height, box.height),
  };
  const shrinkDelay = (CLOSE_PRE_MS + CLOSE_RISE_MS - 20) / 1000;
  const posTransition = {
    duration: CLOSE_SHRINK_MS / 1000,
    delay: shrinkDelay,
    ease: [K2A_EASE, K2B_EASE] as unknown as [typeof K2A_EASE, typeof K2B_EASE], // 逐段缓动
    times: [0, CLOSE_K2A_MS / CLOSE_SHRINK_MS, 1],
  };

  return createPortal(
    <AnimatePresence>
      <motion.div
        key={session.id}
        className="fixed z-[120] flex items-center justify-center overflow-hidden rounded-[2px]"
        style={{ backgroundColor: session.color }}
        initial={open ? { ...box, opacity: 1 } : { ...full, opacity: 0 }}
        animate={
          open
            ? { ...full, opacity: 0 }
            : {
                left: [full.left, mid.left, box.left],
                top: [full.top, mid.top, box.top],
                width: [full.width, mid.width, box.width],
                height: [full.height, mid.height, box.height],
                opacity: 1,
              }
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
            : {
                // K0 子页缩走 → K1 灰块淡入 → K2A 加速 → K2B 长滑行落位
                left: posTransition,
                top: posTransition,
                width: posTransition,
                height: posTransition,
                opacity: { duration: CLOSE_RISE_MS / 1000, ease: "easeOut", delay: CLOSE_PRE_MS / 1000 },
              }
        }
      >
        {Icon && (
          // SVG 图标与块同步：打开随块放大；关闭走同样的 K2A/K2B（图标先冲后滑，落回 1x）
          <motion.span
            className="flex size-4 items-center justify-center text-foreground"
            initial={{ scale: open ? 1 : ICON_MAX_SCALE, opacity: 1 }}
            animate={
              open
                ? { scale: ICON_MAX_SCALE, opacity: 1 }
                : { scale: [ICON_MAX_SCALE, mix(ICON_MAX_SCALE, 1), 1], opacity: 1 }
            }
            transition={open ? { duration: OPEN_MS / 1000, ease: OPEN_EASE } : posTransition}
          >
            <Icon className="size-4" />
          </motion.span>
        )}
      </motion.div>
    </AnimatePresence>,
    document.body,
  );
}
