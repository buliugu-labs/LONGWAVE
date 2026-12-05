import * as React from "react";
import { Link, useNavigate } from "react-router";

import { ArrowLeft, ChevronRight } from "lucide-react";
import { motion } from "motion/react";
import { useTranslation } from "react-i18next";

import { Button } from "~/components/ui/button";
import { closeSettingsZoom, hasSettingsZoomOrigin, useZoomClosing } from "~/lib/settings-zoom";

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
  const navigate = useNavigate();
  // 返回缩放动画前奏：灰块升起前，整版元素先缩小 20% + 淡出
  const zoomClosing = useZoomClosing();

  // 返回宫格：若有宫格图标的记录，色块从全屏缩回图标位置（打开动画的倒放）；否则裸导航
  const goBack = () => {
    const go = () => navigate(backTo);
    if (backTo === "/settings" && hasSettingsZoomOrigin() && closeSettingsZoom(go)) return;
    go();
  };

  return (
    <div className="mx-auto min-h-svh w-full max-w-3xl px-4 py-6">
      <motion.div
        style={{ transformOrigin: "50% 40%" }}
        initial={{ opacity: 0, y: 14 }}
        animate={
          zoomClosing
            ? { opacity: 0, y: 0, scale: 0.8 }
            : { opacity: 1, y: 0, scale: 1 }
        }
        transition={
          zoomClosing
            ? { duration: 0.14, ease: [0.5, 1, 0.89, 1] }
            : { duration: 0.28, ease: [0.32, 0.72, 0, 1] }
        }
      >
        <div className="mb-4 flex items-center gap-2">
          <Button variant="ghost" size="icon" onClick={goBack} aria-label={t("settings_page.back")}>
            <ArrowLeft className="size-4" />
          </Button>
          <h1 className="text-xl font-semibold">{title}</h1>
        </div>
        <div className="space-y-4 pb-8">{children}</div>
      </motion.div>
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
