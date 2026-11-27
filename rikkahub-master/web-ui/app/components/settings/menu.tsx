import * as React from "react";
import { Link } from "react-router";

import { ArrowLeft, ChevronRight } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "~/components/ui/button";

/** 二级设置页统一外壳：返回箭头 + 标题 + 内容列 */
export function SettingsPageShell({
  title,
  children,
  backTo = "/settings",
}: {
  title: string;
  children: React.ReactNode;
  backTo?: string;
}) {
  const { t } = useTranslation();
  return (
    <div className="mx-auto min-h-svh w-full max-w-3xl px-4 py-6">
      <div className="mb-4 flex items-center gap-2">
        <Button variant="ghost" size="icon" asChild aria-label={t("settings_page.back")}>
          <Link to={backTo}>
            <ArrowLeft className="size-4" />
          </Link>
        </Button>
        <h1 className="text-xl font-semibold">{title}</h1>
      </div>
      <div className="space-y-4 pb-8">{children}</div>
    </div>
  );
}

/** 分组卡片（对应安卓端 CardGroup） */
export function MenuGroup({ title, children }: { title?: string; children: React.ReactNode }) {
  return (
    <section className="space-y-2">
      {title && <h2 className="px-1 text-sm font-medium text-muted-foreground">{title}</h2>}
      <div className="divide-y divide-border rounded-xl border border-border bg-card">{children}</div>
    </section>
  );
}

export function MenuLink({
  to,
  icon: Icon,
  title,
  description,
}: {
  to: string;
  icon: React.ComponentType<{ className?: string }>;
  title: string;
  description?: string;
}) {
  return (
    <Link to={to} className="flex items-center gap-3 px-4 py-3.5 hover:bg-accent/50">
      <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/15 text-primary">
        <Icon className="size-4" />
      </div>
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium">{title}</div>
        {description && (
          <div className="mt-0.5 truncate text-xs text-muted-foreground">{description}</div>
        )}
      </div>
      <ChevronRight className="size-4 shrink-0 text-muted-foreground" />
    </Link>
  );
}
