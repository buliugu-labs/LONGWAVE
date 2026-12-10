import * as React from "react";
import { Link } from "react-router";

import { ArrowLeft, Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "~/components/ui/button";

export function assistantSectionPath(assistantId: string, section?: string): string {
  return section
    ? `/settings/assistants/${assistantId}/${section}`
    : `/settings/assistants/${assistantId}`;
}

/** 分区子页的统一头部：返回主页 + 分区标题 + 保存中提示 */
export function SectionShell({
  assistantId,
  title,
  children,
}: {
  assistantId: string;
  title: string;
  children: React.ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <div className="mx-auto min-h-svh w-full max-w-5xl px-4 py-6 desk:px-10 desk:py-8">
      <div className="mb-2 flex items-center gap-2">
        <Button variant="ghost" size="icon-sm" asChild aria-label={t("settings_page.back")}>
          <Link to={assistantSectionPath(assistantId)}>
            <ArrowLeft className="size-4" />
          </Link>
        </Button>
        <h1 className="text-xl font-semibold">{title}</h1>
      </div>
      <div className="mx-auto max-w-3xl space-y-6 pb-12">{children}</div>
    </div>
  );
}

export function SectionLoading() {
  return (
    <div className="flex min-h-svh items-center justify-center text-muted-foreground">
      <Loader2 className="size-5 animate-spin" />
    </div>
  );
}

/** 尚未移植的功能占位块 */
export function ComingSoon({ message }: { message: string }) {
  return (
    <div className="rounded-xl border border-dashed p-6 text-center text-sm text-muted-foreground">
      {message}
    </div>
  );
}

/** 分组（对应 Android 的 CardGroup，桌面端"无边界"：容器不画框，靠行 hover 界定） */
export function SettingGroup({
  title,
  children,
}: {
  title?: string;
  children: React.ReactNode;
}) {
  const { t } = useTranslation();
  void t; // i18n context for children
  return (
    <section className="space-y-2">
      {title && <h2 className="px-1 text-sm font-medium text-muted-foreground">{title}</h2>}
      <div className="space-y-1">{children}</div>
    </section>
  );
}
