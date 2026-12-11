import * as React from "react";
import { useTranslation } from "react-i18next";

import { Button } from "~/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";
import { Input } from "~/components/ui/input";
import { registerNativeBackHandler } from "~/lib/native-back";

/**
 * Promise 化的自绘 prompt/confirm（替代 window.prompt / window.confirm）。
 *
 * 背景：Android WebView 不接管 window.prompt/confirm，会弹系统原生灰框
 * （样式失控、不可主题化）；桌面浏览器原生框同样与应用风格割裂。
 * 这里提供事件回调里可直接 await 的命令式 API，UI 由挂在 root.tsx 的
 * <AppDialogHost /> 用应用自己的 shadcn Dialog 渲染：
 *
 *   const name = await promptDialog({ title: t("..."), defaultValue });  // 取消 → null
 *   const ok = await confirmDialog({ title: t("..."), destructive });     // 取消 → false
 *
 * 多次并发调用按队列逐个弹出；Esc / 点遮罩 / 右上角 × 一律视为取消；
 * 安卓返回键（native back bridge）由宿主优先消化用于关当前弹窗，
 * 避免穿透到抽屉或页面导航。
 */

export type PromptDialogOptions = {
  /** 主标题（原 window.prompt 的提示文案） */
  title?: string;
  /** 次级说明文字 */
  description?: string;
  defaultValue?: string;
  placeholder?: string;
  /** 覆盖默认的确认/取消按钮文案 */
  confirmLabel?: string;
  cancelLabel?: string;
};

export type ConfirmDialogOptions = {
  title?: string;
  description?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  /** 删除等破坏性操作：确认按钮用 destructive 样式 */
  destructive?: boolean;
};

type PromptRequest = {
  id: number;
  kind: "prompt";
  options: PromptDialogOptions;
  resolve: (value: string | null) => void;
};

type ConfirmRequest = {
  id: number;
  kind: "confirm";
  options: ConfirmDialogOptions;
  resolve: (value: boolean) => void;
};

type DialogRequest = PromptRequest | ConfirmRequest;

let nextId = 1;
const queue: DialogRequest[] = [];
const listeners = new Set<() => void>();

function notify(): void {
  for (const listener of [...listeners]) {
    listener();
  }
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function currentRequest(): DialogRequest | undefined {
  return queue[0];
}

function settle(id: number, value: string | null | boolean): void {
  const index = queue.findIndex((request) => request.id === id);
  if (index < 0) return;
  const [request] = queue.splice(index, 1);
  notify();
  if (request.kind === "prompt") {
    request.resolve(value as string | null);
  } else {
    request.resolve(value === true);
  }
}

/** 弹单行输入框（window.prompt 替代）；取消/关闭 resolve null */
export function promptDialog(options: PromptDialogOptions = {}): Promise<string | null> {
  return new Promise<string | null>((resolve) => {
    queue.push({ id: nextId++, kind: "prompt", options, resolve });
    notify();
  });
}

/** 弹确认框（window.confirm 替代）；取消/关闭 resolve false */
export function confirmDialog(options: ConfirmDialogOptions = {}): Promise<boolean> {
  return new Promise<boolean>((resolve) => {
    queue.push({ id: nextId++, kind: "confirm", options, resolve });
    notify();
  });
}

function cancelCurrent(): void {
  const request = currentRequest();
  if (!request) return;
  settle(request.id, request.kind === "prompt" ? null : false);
}

/**
 * 弹窗宿主：挂在 root 布局里一次即可（AppContent 内、Outlet 之后，
 * 保证 native back handler 注册顺序在页面内部 handler 之后=LIFO 先跑）。
 */
export function AppDialogHost() {
  const [request, setRequest] = React.useState<DialogRequest | undefined>(currentRequest);

  React.useEffect(
    () =>
      subscribe(() => {
        setRequest(currentRequest());
      }),
    [],
  );

  // 安卓返回键：有弹窗打开时优先消化，关掉当前弹窗而不是穿透到抽屉/导航
  React.useEffect(
    () =>
      registerNativeBackHandler(() => {
        if (queue.length === 0) return false;
        cancelCurrent();
        return true;
      }),
    [],
  );

  if (!request) return null;

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) cancelCurrent();
      }}
    >
      <DialogFrame key={request.id} request={request} />
    </Dialog>
  );
}

function DialogFrame({ request }: { request: DialogRequest }) {
  const { t } = useTranslation();
  const [value, setValue] = React.useState(
    request.kind === "prompt" ? (request.options.defaultValue ?? "") : "",
  );
  const inputRef = React.useRef<HTMLInputElement>(null);

  React.useEffect(() => {
    if (request.kind !== "prompt") return;
    inputRef.current?.focus();
    if (request.options.defaultValue) {
      inputRef.current?.select();
    }
  }, [request]);

  const title = request.options.title ?? t("app_dialog.default_title");
  const description = request.options.description;
  const confirmLabel = request.options.confirmLabel ?? t("app_dialog.confirm");
  const cancelLabel = request.options.cancelLabel ?? t("app_dialog.cancel");
  const destructive = request.kind === "confirm" && request.options.destructive === true;

  const handleConfirm = () => {
    if (request.kind === "prompt") {
      settle(request.id, value);
    } else {
      settle(request.id, true);
    }
  };

  return (
    <DialogContent className="sm:max-w-md">
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription className={description ? undefined : "sr-only"}>
          {description ?? ""}
        </DialogDescription>
      </DialogHeader>
      {request.kind === "prompt" && (
        <Input
          ref={inputRef}
          value={value}
          placeholder={request.options.placeholder}
          onChange={(event) => setValue(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              handleConfirm();
            }
          }}
        />
      )}
      <DialogFooter>
        <Button type="button" variant="outline" onClick={cancelCurrent}>
          {cancelLabel}
        </Button>
        <Button
          type="button"
          variant={destructive ? "destructive" : "default"}
          onClick={handleConfirm}
        >
          {confirmLabel}
        </Button>
      </DialogFooter>
    </DialogContent>
  );
}
