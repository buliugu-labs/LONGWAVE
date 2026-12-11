import * as React from "react";

const MOBILE_BREAKPOINT = 768;

/**
 * 移动/桌面「结构」判据：纯视口宽度。
 * - 手机（<768px）→ 移动结构：Sidebar 走 Sheet 覆盖抽屉、单列布局；
 * - 宽屏（含平板）→ 桌面推挤结构：Sidebar 与内容并排共存（DeepSeek/桌面端形态），
 *   平板用户明确要求共存式而非覆盖式。
 * 触摸行为增强（大触点、手机样式输入框、边缘滑动手势）由 pointer: coarse
 * 另行判定（见 app.css 的 desk:/mob: 变体与本文件无关的 CSS 媒体查询），
 * 与本钩子正交：平板 = 桌面结构 + 触摸行为。
 */
export function useIsMobile() {
  const [isMobile, setIsMobile] = React.useState<boolean | undefined>(undefined);

  React.useEffect(() => {
    const mql = window.matchMedia(`(max-width: ${MOBILE_BREAKPOINT - 1}px)`);
    const onChange = () => {
      setIsMobile(window.innerWidth < MOBILE_BREAKPOINT);
    };
    mql.addEventListener("change", onChange);
    setIsMobile(window.innerWidth < MOBILE_BREAKPOINT);
    return () => mql.removeEventListener("change", onChange);
  }, []);

  return !!isMobile;
}
