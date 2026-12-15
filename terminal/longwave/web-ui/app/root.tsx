import {
  isRouteErrorResponse,
  Links,
  Meta,
  Outlet,
  Scripts,
  ScrollRestoration,
  useLocation,
  useNavigate,
} from "react-router";

import * as React from "react";

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Route } from "./+types/root";
import { useSettingsSubscription } from "~/stores";
import "./app.css";
import "./i18n";
import { Toaster } from "./components/ui/sonner";
import { ThemeProvider } from "./components/theme-provider";
import { SettingsThemeSync } from "./components/settings/theme-sync";
import { DisplayPrefsSync } from "./components/display-prefs-sync";
import { SettingsZoomHost, closeSettingsZoomIfRecorded } from "./lib/settings-zoom";
import { installNativeBackBridge, registerNativeBackHandler } from "./lib/native-back";
import { WebAuthGate } from "./components/web-auth-gate";
import { AppDialogHost } from "./components/dialog-service";
import { OnboardingGate } from "./components/onboarding";
import { DesktopCloseBridge } from "./components/desktop-close-bridge";

const queryClient = new QueryClient();

export const links: Route.LinksFunction = () => [
  { rel: "icon", href: "/favicon.ico", type: "image/x-icon", sizes: "any" },
];

export function Layout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <head>
        <meta charSet="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        <Meta />
        <Links />
      </head>
      <body>
        {children}
        <ScrollRestoration />
        <Scripts />
      </body>
    </html>
  );
}

/**
 * 系统返回桥：native 的 onBackPressed 会先问 window.__lwNativeBack()。
 * 这里认领「有转场记录」的返回——播反放动画并由动画内部导航，与页面内返回按钮完全同路。
 */
function NativeBackBridge() {
  const navigate = useNavigate();
  const location = useLocation();

  React.useEffect(() => installNativeBackBridge(), []);
  React.useEffect(
    () => registerNativeBackHandler(() => closeSettingsZoomIfRecorded(navigate, location.pathname)),
    [navigate, location.pathname],
  );
  return null;
}

function AppContent() {
  useSettingsSubscription();
  return (
    <ThemeProvider defaultTheme="system">
      <SettingsThemeSync />
      <DisplayPrefsSync />
      <NativeBackBridge />
      <KeyboardFocusGuard />
      <Outlet />
      <OnboardingGate />
      <WebAuthGate />
      <SettingsZoomHost />
      <AppDialogHost />
      <DesktopCloseBridge />
      <Toaster position="top-center" />
    </ThemeProvider>
  );
}

/**
 * 键盘弹出把视口压矮后的兜底：确保聚焦的输入框仍留在可视区内。
 * 背景：native 壳消费了 IME insets（见 MainActivity.kt——不消费的话 Chromium 的
 * OSK 视觉视口处理会和壳层 padding 动画抢同一段位移，键盘弹起时整页鬼畜抖动），
 * 副作用是 Chromium 不再自动把聚焦元素滚到键盘上方。底部 composer 天然贴底不受
 * 影响；可滚动页面中部的输入框（如助手编辑页的提示词）可能被键盘盖住。
 * 保守策略：只在视口明显变矮（键盘弹出方向）且元素真的出界时才 nearest 滚动一次。
 */
function KeyboardFocusGuard() {
  React.useEffect(() => {
    let lastH = window.innerHeight;
    const onResize = () => {
      const h = window.innerHeight;
      const shrunk = h < lastH - 50;
      lastH = h;
      if (!shrunk) return;
      const el = document.activeElement;
      if (!(el instanceof HTMLElement)) return;
      if (!el.matches('input, textarea, [contenteditable="true"]')) return;
      // 等两帧让这次 resize 的布局稳定（键盘动画期间 resize 会连发）
      requestAnimationFrame(() =>
        requestAnimationFrame(() => {
          const rect = el.getBoundingClientRect();
          if (rect.bottom > window.innerHeight || rect.top < 0) {
            el.scrollIntoView({ block: "nearest" });
          }
        }),
      );
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  return null;
}

export default function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <AppContent />
    </QueryClientProvider>
  );
}

export function HydrateFallback() {
  return (
    <div className="flex items-center justify-center h-screen w-screen bg-background">
      <div className="flex items-center gap-1.5">
        {[0, 1, 2].map((i) => (
          <div
            key={i}
            className="h-2.5 w-2.5 rounded-full bg-primary animate-bounce"
            style={{ animationDelay: `${i * 0.15}s` }}
          />
        ))}
      </div>
    </div>
  );
}

export function ErrorBoundary({ error }: Route.ErrorBoundaryProps) {
  let message = "Oops!";
  let details = "An unexpected error occurred.";
  let stack: string | undefined;

  if (isRouteErrorResponse(error)) {
    message = error.status === 404 ? "404" : "Error";
    details =
      error.status === 404 ? "The requested page could not be found." : error.statusText || details;
  } else if (import.meta.env.DEV && error && error instanceof Error) {
    details = error.message;
    stack = error.stack;
  }

  return (
    <main className="flex items-center justify-center min-h-screen bg-background p-4">
      <div className="max-w-md w-full space-y-6 text-center">
        <div className="space-y-3">
          <h1 className="text-6xl font-bold text-primary">{message}</h1>
          <p className="text-lg text-muted-foreground">{details}</p>
        </div>
        {stack && (
          <pre className="text-left text-xs bg-muted p-4 rounded-lg overflow-x-auto max-h-[400px] overflow-y-auto">
            <code className="text-muted-foreground">{stack}</code>
          </pre>
        )}
        <button
          onClick={() => (window.location.href = "/")}
          className="inline-flex items-center justify-center px-6 py-2.5 text-sm font-medium text-primary-foreground bg-primary rounded-md hover:bg-primary/90 transition-colors"
        >
          Back to Home
        </button>
      </div>
    </main>
  );
}
