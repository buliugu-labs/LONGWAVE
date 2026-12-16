import * as React from "react";
import { Link, useLocation, useNavigate } from "react-router";

import { ArrowLeft, ChevronRight } from "lucide-react";
import { motion } from "motion/react";
import { useTranslation } from "react-i18next";

import { Button } from "~/components/ui/button";
import { closeSettingsZoom, useZoomClosing } from "~/lib/settings-zoom";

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
  const location = useLocation();
  // 返回缩放动画前奏：灰块升起前，本整版元素先缩小 20% + 淡出（只认以本页为源的关闭）
  const zoomClosing = useZoomClosing(location.pathname);

  // 有本页的「打开」记录（宫格进来的 or 主页快链直跳的）就走缩放返回，目的地由栈里那条 origin 定；
  // 没记录（直接输 URL / 刷新进来）才裸导航回 backTo
  const goBack = () => {
    if (closeSettingsZoom(navigate, location.pathname)) return;
    navigate(backTo);
  };

  return (
    <div className="mx-auto min-h-svh w-full max-w-5xl px-4 py-6 desk:px-10 desk:py-8">
      <motion.div
        style={{ transformOrigin: "50% 40%" }}
        initial={{ opacity: 0, y: 14 }}
        animate={zoomClosing ? { opacity: 0, y: 0, scale: 0.8 } : { opacity: 1, y: 0, scale: 1 }}
        transition={
          zoomClosing
            ? { duration: 0.14, ease: [0.5, 1, 0.89, 1] }
            : { duration: 0.28, ease: [0.32, 0.72, 0, 1] }
        }
      >
        {/* 头行几何（容器宽度/内距/按钮尺寸）与宫格页对齐：子页返回 → 宫格返回 可原地连点 */}
        <div className="mb-2 flex items-center gap-2">
          <Button
            variant="ghost"
            size="icon-sm"
            onClick={goBack}
            aria-label={t("settings_page.back")}
          >
            <ArrowLeft className="size-4" />
          </Button>
          <h1 className="text-xl font-semibold">{title}</h1>
        </div>
        <div className="mx-auto max-w-3xl space-y-4 pb-8">{children}</div>
      </motion.div>
    </div>
  );
}

/** 分组（对应安卓端 CardGroup，桌面端"无边界"：容器不画框，行本身 hover 才现形） */
export function MenuGroup({ title, children }: { title?: string; children: React.ReactNode }) {
  return (
    <section className="space-y-2">
      {title && <h2 className="px-1 text-sm font-medium text-muted-foreground">{title}</h2>}
      <div className="space-y-1">{children}</div>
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
    <Link to={to} className="flex items-center gap-3 rounded-card px-4 py-3.5 hover:bg-accent/50">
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
