/**
 * 系统返回桥（安卓壳 onBackPressed 调用）：
 * native 先问 window.__lwNativeBack()——任一已注册 handler 返回 true 即视为「这条返回已被消化」
 * （播了转场反放、关了抽屉等），native 什么都不做；
 * 全部返回 false（或桥不存在）时 native 才回退到 WebView history 后退 / 退出应用。
 *
 * handler 约定：同步、无副作用地「认领」返回；认领了的自己负责后续导航/动画。
 */
type BackHandler = () => boolean;

const handlers: BackHandler[] = [];

/** 注册「能消化返回」的 handler，返回反注册函数；后注册的先跑（LIFO） */
export function registerNativeBackHandler(handler: BackHandler): () => void {
  handlers.unshift(handler);
  return () => {
    const i = handlers.indexOf(handler);
    if (i >= 0) handlers.splice(i, 1);
  };
}

/**
 * 仍开着的 Radix 弹层（下拉菜单 / Select / 气泡 / 对话框 / 警告框）。
 * 这类弹层不注册 back handler，返回键原先会直接落到「关抽屉」那层，
 * 表现为菜单和抽屉一起关（B2）。
 */
const OPEN_DISMISSABLE_SELECTOR = [
  '[role="menu"][data-state="open"]',
  '[role="listbox"][data-state="open"]',
  '[role="dialog"][data-state="open"]',
  '[role="alertdialog"][data-state="open"]',
].join(",");

/**
 * 有打开的 Radix 弹层时，返回键先派发 Escape——Radix DismissableLayer
 * 只关「栈顶」那一层，天然逐层消化（菜单关了下次返回才轮到抽屉/导航）。
 * 返回 true 表示这条返回已被弹层认领。
 */
function dismissTopOverlay(): boolean {
  if (!document.querySelector(OPEN_DISMISSABLE_SELECTOR)) return false;
  document.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "Escape",
      code: "Escape",
      bubbles: true,
      cancelable: true,
    }),
  );
  return true;
}

/** 根布局 effect 里挂 window 桥（模块顶层不碰 window，SSR/预渲染友好） */
export function installNativeBackBridge(): () => void {
  const w = window as Window & { __lwNativeBack?: () => boolean };
  w.__lwNativeBack = () => dismissTopOverlay() || handlers.some((h) => h());
  return () => {
    delete w.__lwNativeBack;
  };
}
