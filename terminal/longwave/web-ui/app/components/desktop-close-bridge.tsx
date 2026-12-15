import * as React from "react";

import { Minimize2, Power } from "lucide-react";
import { useTranslation } from "react-i18next";

import Logo from "~/components/logo";
import { Button } from "~/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";

type TauriInvoke = (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;

type ShellWindow = Window & {
  __TAURI_INTERNALS__?: { invoke?: TauriInvoke };
  __lwShellRequestClose?: () => void;
};

function getTauriInvoke(): TauriInvoke | null {
  if (typeof window === "undefined") return null;
  const internals = (window as ShellWindow).__TAURI_INTERNALS__;
  if (!internals || typeof internals.invoke !== "function") return null;
  return internals.invoke.bind(internals);
}

/**
 * 桌面壳退出确认：Tauri 壳收到窗口关闭请求后，不再弹系统原生 MessageDialog，
 * 而是调用 window.__lwShellRequestClose 让这里用应用自己的 Dialog 渲染确认框；
 * 用户选择后经 shell_close_decision 命令回传壳（quit / tray）。
 */
export function DesktopCloseBridge() {
  const { t } = useTranslation();
  const [open, setOpen] = React.useState(false);
  const invokeRef = React.useRef<TauriInvoke | null>(null);

  React.useEffect(() => {
    const invoke = getTauriInvoke();
    if (!invoke) return;
    invokeRef.current = invoke;
    const w = window as ShellWindow;
    w.__lwShellRequestClose = () => setOpen(true);
    void invoke("shell_close_bridge_ready").catch(() => null);
    return () => {
      if (w.__lwShellRequestClose) delete w.__lwShellRequestClose;
    };
  }, []);

  const decide = (action: "quit" | "tray") => {
    setOpen(false);
    void invokeRef.current?.("shell_close_decision", { action })?.catch(() => null);
  };

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent
        showCloseButton={false}
        className="max-w-[calc(100%-2rem)] gap-0 overflow-hidden rounded-xl p-0 desk:max-w-md"
      >
        <div className="flex flex-col items-center gap-3 px-6 pt-7 pb-5 text-center">
          <div className="flex size-12 items-center justify-center rounded-xl bg-primary/10 text-primary">
            <Logo className="size-7" />
          </div>
          <DialogHeader className="gap-1.5 text-center">
            <DialogTitle className="text-xl font-semibold">{t("quit_dialog.title")}</DialogTitle>
            <DialogDescription className="text-sm leading-relaxed">
              {t("quit_dialog.desc")}
            </DialogDescription>
          </DialogHeader>
        </div>

        <div className="grid gap-2 px-6 pb-5">
          <button
            type="button"
            onClick={() => decide("tray")}
            className="group flex w-full items-center gap-3 rounded-lg border border-border bg-card px-4 py-3 text-left transition-colors hover:border-primary/50 hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
          >
            <span className="flex size-9 shrink-0 items-center justify-center rounded-md bg-muted text-foreground transition-colors group-hover:bg-primary/10 group-hover:text-primary">
              <Minimize2 className="size-4" />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-medium">{t("quit_dialog.tray")}</span>
              <span className="mt-0.5 block text-xs leading-relaxed text-muted-foreground">
                {t("quit_dialog.tray_desc")}
              </span>
            </span>
          </button>

          <button
            type="button"
            onClick={() => decide("quit")}
            className="group flex w-full items-center gap-3 rounded-lg border border-border bg-card px-4 py-3 text-left transition-colors hover:border-destructive/50 hover:bg-destructive/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
          >
            <span className="flex size-9 shrink-0 items-center justify-center rounded-md bg-muted text-muted-foreground transition-colors group-hover:bg-destructive/10 group-hover:text-destructive">
              <Power className="size-4" />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-medium">{t("quit_dialog.quit")}</span>
              <span className="mt-0.5 block text-xs leading-relaxed text-muted-foreground">
                {t("quit_dialog.quit_desc")}
              </span>
            </span>
          </button>
        </div>

        <div className="flex items-center justify-end border-t border-border bg-muted/30 px-4 py-2.5">
          <Button
            variant="ghost"
            size="sm"
            className="rounded-[3px]"
            onClick={() => setOpen(false)}
          >
            {t("quit_dialog.cancel")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
