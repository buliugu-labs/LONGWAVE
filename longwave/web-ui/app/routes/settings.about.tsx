import { useTranslation } from "react-i18next";

import { SettingsPageShell } from "~/components/settings/menu";
import Logo from "~/components/logo";

const BRAND_GRADIENT =
  "linear-gradient(90deg, #cc00c0 0%, #cc00c0 20%, #fe6400 56%, #fe6400 68%, #00cc94 100%)";

export default function SettingsAboutPage() {
  const { t } = useTranslation();

  return (
    <SettingsPageShell title={t("settings_page.entry_about")}>
      <div className="flex flex-col items-center gap-3 py-8">
        {/* 品牌锁：与首页侧栏顶部同款——渐变发丝线 + 波纹标 + LONGWAVE 字标 */}
        <div className="inline-flex flex-col items-stretch">
          <div className="h-[2px] self-stretch rounded-t-[3px]" style={{ background: BRAND_GRADIENT }} />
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

      {/* 链接位占位：后续放 Longwave 自己的仓库/官网地址 */}
      <div className="space-y-1">
        <div className="flex items-center gap-3 rounded-xl px-4 py-3">
          <div className="h-4 w-44 rounded bg-muted/40" />
        </div>
        <div className="flex items-center gap-3 rounded-xl px-4 py-3">
          <div className="h-4 w-44 rounded bg-muted/40" />
        </div>
      </div>

      <div className="space-y-1 px-4 py-3 text-xs text-muted-foreground">
        <div>UA: {navigator.userAgent}</div>
        <div>Platform: {navigator.platform}</div>
      </div>
    </SettingsPageShell>
  );
}
