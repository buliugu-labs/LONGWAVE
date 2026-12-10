import * as React from "react";

const MOBILE_BREAKPOINT = 768;

/**
 * 移动/触摸布局判据：窄视口 **或** 粗指针（触摸设备）。
 * 平板宽度越过 768 但主指针是手指——纯宽度判据会把它丢进桌面布局
 * （hover 依赖的 affordance、小触摸目标、无抽屉手势），实测难用；
 * 与 app.css 的 mob:/desk: 自定义变体保持同一判据（宽度 + pointer）。
 * 触摸笔记本主指针通常是 fine（触控板），仍走桌面布局，不受影响。
 */
export function useIsMobile() {
  const [isMobile, setIsMobile] = React.useState<boolean | undefined>(undefined);

  React.useEffect(() => {
    const width = window.matchMedia(`(max-width: ${MOBILE_BREAKPOINT - 1}px)`);
    const touch = window.matchMedia("(pointer: coarse)");
    const onChange = () => {
      setIsMobile(width.matches || touch.matches);
    };
    width.addEventListener("change", onChange);
    touch.addEventListener("change", onChange);
    onChange();
    return () => {
      width.removeEventListener("change", onChange);
      touch.removeEventListener("change", onChange);
    };
  }, []);

  return !!isMobile;
}
