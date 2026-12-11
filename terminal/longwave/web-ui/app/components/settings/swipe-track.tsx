import * as React from "react";

/** 手势起点落在这些交互控件上时不劫持切栏（滑块/输入框/按钮/链接等） */
const INTERACTIVE_SELECTOR =
  'input,select,textarea,button,a,[role="switch"],[role="slider"],[role="tab"],[data-swipe-exclude]';

/** 手势起点在这些弹层内时不触发切栏（对话框/菜单/下拉/提示条等） */
const OVERLAY_SELECTOR =
  '[role="dialog"],[role="alertdialog"],[role="listbox"],[role="menu"],[data-sonner-toaster],[data-swipe-exclude]';

const CLAIM_DISTANCE = 12; // px：水平位移超过该值且横向占主导才开始跟手
const EDGE_DAMPING = 0.25; // 首/尾栏继续往外拉的阻尼系数
const FLICK_VELOCITY = 0.35; // px/ms：甩动切栏的最低速度
const FLICK_MIN_DISTANCE = 24; // px：甩动切栏的最小位移（防手抖）
const SNAP_RATIO = 0.25; // 位移超过视口宽度的比例即吸附到邻栏

interface GestureState {
  id: number;
  startX: number;
  startY: number;
  lastX: number;
  lastTime: number;
  velocity: number; // px/ms，指数平滑
  claimed: boolean; // 是否已劫持该手势（横向占主导）
  suppressed: boolean; // 本次手势不参与切栏
}

export interface SwipeTabsApi {
  height: number | undefined;
  trackStyle: React.CSSProperties;
  viewportRef: React.RefObject<HTMLDivElement | null>;
  panelRef: (index: number) => (el: HTMLDivElement | null) => void;
}

/**
 * 栏目滑动切栏手势（document 级监听：整屏任意位置起手都能触发，含空白区域）。
 * - 纵向滚动始终交给浏览器（仅在横向手势被劫持后才 preventDefault）；
 * - 起点在滑块/输入框/按钮等交互控件、或弹窗/菜单等浮层内时不劫持；
 * - PC 鼠标不产生 touch 事件，桌面端零影响。
 * 与 <SwipeTrack> 配合使用：children 按顺序与栏目一一对应。
 */
export function useSwipeTabs({
  count,
  active,
  onSwipe,
}: {
  count: number;
  active: number;
  onSwipe: (next: number) => void;
}): SwipeTabsApi {
  const viewportRef = React.useRef<HTMLDivElement | null>(null);
  const panelRefs = React.useRef<Array<HTMLDivElement | null>>([]);
  const gestureRef = React.useRef<GestureState | null>(null);
  const activeRef = React.useRef(active);
  activeRef.current = active;
  const onSwipeRef = React.useRef(onSwipe);
  onSwipeRef.current = onSwipe;
  const [drag, setDrag] = React.useState({ x: 0, engaged: false });
  const [height, setHeight] = React.useState<number | undefined>(undefined);

  // 视口高度跟随当前栏目内容（切栏/内容增删时平滑过渡）
  React.useLayoutEffect(() => {
    const el = panelRefs.current[active];
    if (!el) return;
    const update = () => setHeight(el.offsetHeight);
    update();
    const observer = new ResizeObserver(update);
    observer.observe(el);
    return () => observer.disconnect();
  }, [active]);

  // 手势监听挂在 document 上：整屏任意位置（含空白区域）起手都能触发切栏。
  // touchmove 用非 passive 原生监听，仅在劫持横向手势后 preventDefault。
  React.useEffect(() => {
    const findTouch = (list: TouchList, id: number) => {
      for (let i = 0; i < list.length; i += 1) {
        if (list[i].identifier === id) return list[i];
      }
      return undefined;
    };

    const onStart = (event: TouchEvent) => {
      if (event.touches.length !== 1) {
        gestureRef.current = null; // 多指（捏合等）不参与
        return;
      }
      const touch = event.touches[0];
      const target = event.target;
      const suppressed =
        target instanceof Element &&
        (target.closest(INTERACTIVE_SELECTOR) !== null ||
          target.closest(OVERLAY_SELECTOR) !== null);
      gestureRef.current = {
        id: touch.identifier,
        startX: touch.clientX,
        startY: touch.clientY,
        lastX: touch.clientX,
        lastTime: performance.now(),
        velocity: 0,
        claimed: false,
        suppressed,
      };
    };

    const onMove = (event: TouchEvent) => {
      const gesture = gestureRef.current;
      if (!gesture) return;
      const touch = findTouch(event.touches, gesture.id) ?? event.touches[0];
      if (!touch) return;
      const now = performance.now();
      const dt = now - gesture.lastTime;
      if (dt > 0) {
        gesture.velocity = gesture.velocity * 0.6 + ((touch.clientX - gesture.lastX) / dt) * 0.4;
      }
      gesture.lastX = touch.clientX;
      gesture.lastTime = now;
      if (gesture.suppressed) return;
      const dx = touch.clientX - gesture.startX;
      const dy = touch.clientY - gesture.startY;
      if (!gesture.claimed) {
        // 横向未占主导或未过阈值：不劫持，保留纵向滚动
        if (Math.abs(dx) < CLAIM_DISTANCE || Math.abs(dx) < Math.abs(dy) * 1.5) return;
        gesture.claimed = true;
      }
      event.preventDefault();
      const currentIndex = activeRef.current;
      const atEdge = (currentIndex === 0 && dx > 0) || (currentIndex === count - 1 && dx < 0);
      setDrag({ x: atEdge ? dx * EDGE_DAMPING : dx, engaged: true });
    };

    const onEnd = (event: TouchEvent, cancelled: boolean) => {
      const gesture = gestureRef.current;
      gestureRef.current = null;
      setDrag({ x: 0, engaged: false });
      if (cancelled || !gesture || !gesture.claimed || gesture.suppressed) return;
      const touch = findTouch(event.changedTouches, gesture.id) ?? event.changedTouches[0];
      const dx = touch ? touch.clientX - gesture.startX : 0;
      const width = viewportRef.current?.clientWidth ?? 1;
      const flicked =
        Math.abs(gesture.velocity) > FLICK_VELOCITY &&
        Math.sign(gesture.velocity) === Math.sign(dx);
      if (Math.abs(dx) < width * SNAP_RATIO && !(flicked && Math.abs(dx) > FLICK_MIN_DISTANCE)) {
        return; // 位移不足：弹回当前栏目
      }
      const next = dx < 0 ? activeRef.current + 1 : activeRef.current - 1;
      if (next < 0 || next >= count) return;
      onSwipeRef.current(next);
    };

    const end = (event: TouchEvent) => onEnd(event, false);
    const cancel = (event: TouchEvent) => onEnd(event, true);
    document.addEventListener("touchstart", onStart, { passive: true });
    document.addEventListener("touchmove", onMove, { passive: false });
    document.addEventListener("touchend", end);
    document.addEventListener("touchcancel", cancel);
    return () => {
      document.removeEventListener("touchstart", onStart);
      document.removeEventListener("touchmove", onMove);
      document.removeEventListener("touchend", end);
      document.removeEventListener("touchcancel", cancel);
    };
  }, [count]);

  const panelRef = React.useCallback(
    (index: number) => (el: HTMLDivElement | null) => {
      panelRefs.current[index] = el;
    },
    [],
  );

  const trackStyle: React.CSSProperties = {
    transform: `translate3d(calc(${-active * 100}% + ${drag.x}px), 0, 0)`,
    transition: drag.engaged ? "none" : "transform 280ms cubic-bezier(0.32, 0.72, 0.24, 1)",
  };

  return { height, trackStyle, viewportRef, panelRef };
}

/**
 * 可滑动栏目面板容器：内容跟着手指水平平移，松手吸附到相邻栏目。
 * 手势由 useSwipeTabs 在 document 级接管（整屏可触发），本组件只负责轨道渲染。
 * children 按顺序与栏目一一对应（数量必须等于 count）。
 */
export function SwipeTrack({
  swipe,
  className,
  children,
}: {
  swipe: SwipeTabsApi;
  className?: string;
  children: React.ReactNode;
}) {
  const items = React.Children.toArray(children);
  return (
    <div
      ref={swipe.viewportRef}
      className={"overflow-hidden" + (className ? ` ${className}` : "")}
      style={{ height: swipe.height, transition: "height 220ms ease" }}
    >
      <div className="flex items-start" style={swipe.trackStyle}>
        {items.map((child, index) => (
          <div key={index} ref={swipe.panelRef(index)} className="w-full shrink-0">
            {child}
          </div>
        ))}
      </div>
    </div>
  );
}
