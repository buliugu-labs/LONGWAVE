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

/** 根布局 effect 里挂 window 桥（模块顶层不碰 window，SSR/预渲染友好） */
export function installNativeBackBridge(): () => void {
  const w = window as Window & { __lwNativeBack?: () => boolean };
  w.__lwNativeBack = () => handlers.some((h) => h());
  return () => {
    delete w.__lwNativeBack;
  };
}
