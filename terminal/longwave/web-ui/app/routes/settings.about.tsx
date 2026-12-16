import type { ComponentType } from "react";

import { ExternalLink, Github, Globe } from "lucide-react";
import { useTranslation } from "react-i18next";

import { SettingsPageShell } from "~/components/settings/menu";
import Logo from "~/components/logo";

const BRAND_GRADIENT =
  "linear-gradient(90deg, #cc00c0 0%, #cc00c0 20%, #fe6400 56%, #fe6400 68%, #00cc94 100%)";

const REPOSITORY_URL = "https://github.com/buliugu-labs/LONGWAVE";
const WEBSITE_URL = "https://longwave.buliugu.cloud";

/** 外链行：与菜单行同款几何，右侧换成「打开外部链接」图标 */
function AboutLink({
  href,
  icon: Icon,
  title,
  description,
}: {
  href: string;
  icon: ComponentType<{ className?: string }>;
  title: string;
  description: string;
}) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noopener noreferrer"
      className="flex items-center gap-3 rounded-card px-4 py-3.5 transition-colors hover:bg-accent/50 active:bg-accent/70"
    >
      <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/15 text-primary">
        <Icon className="size-4" />
      </div>
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium">{title}</div>
        <div className="mt-0.5 truncate text-xs text-muted-foreground">{description}</div>
      </div>
      <ExternalLink className="size-4 shrink-0 text-muted-foreground" />
    </a>
  );
}

export default function SettingsAboutPage() {
  const { t } = useTranslation();

  return (
    <SettingsPageShell title={t("settings_page.entry_about")}>
      <div className="flex flex-col items-center gap-3 py-8">
        {/* 品牌锁：与首页侧栏顶部同款——渐变发丝线 + 波纹标 + LONGWAVE 字标 */}
        <div className="inline-flex flex-col items-stretch">
          <div
            className="h-[2px] self-stretch rounded-t-[3px]"
            style={{ background: BRAND_GRADIENT }}
          />
          <div className="flex items-center gap-4 px-2.5 pt-2 pb-3">
            <Logo className="size-10 shrink-0 text-black dark:text-white" />
            <span className="longwave-wordmark shrink-0">LONGWAVE</span>
          </div>
        </div>
        <div className="text-sm text-muted-foreground">
          {/* 平台名按 UA 判定：安卓壳里不再误报 Windows */}
          {/Android/i.test(navigator.userAgent) ? "Android" : "Windows"}{" "}
          {t("settings_page.about_version")}
        </div>
      </div>

      {/* 仓库与官网：各端共用同一张关于页（Android WebView / Windows Tauri / 浏览器） */}
      <div className="space-y-1">
        <AboutLink
          href={REPOSITORY_URL}
          icon={Github}
          title={t("settings_page.about_github")}
          description="github.com/buliugu-labs/LONGWAVE"
        />
        <AboutLink
          href={WEBSITE_URL}
          icon={Globe}
          title={t("settings_page.about_website")}
          description="longwave.buliugu.cloud"
        />
      </div>
    </SettingsPageShell>
  );
}
