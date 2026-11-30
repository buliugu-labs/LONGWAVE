import { Github, Globe } from "lucide-react";
import { useTranslation } from "react-i18next";

import { SettingsPageShell } from "~/components/settings/menu";

export default function SettingsAboutPage() {
  const { t } = useTranslation();

  return (
    <SettingsPageShell title={t("settings_page.entry_about")}>
      <div className="flex flex-col items-center gap-3 py-8">
        <div className="flex size-20 items-center justify-center rounded-3xl bg-primary/15 text-3xl">
          💜
        </div>
        <div className="text-2xl font-semibold">Longwave</div>
        <div className="text-sm text-muted-foreground">
          {t("settings_page.about_version")}
        </div>
      </div>

      <div className="space-y-2 rounded-xl border border-border bg-card divide-y divide-border">
        <a
          href="https://github.com/RikkaApps/RikkaHub"
          target="_blank"
          rel="noreferrer"
          className="flex items-center gap-3 px-4 py-3 hover:bg-accent/50"
        >
          <Github className="size-4 text-muted-foreground" />
          <span className="flex-1 text-sm">GitHub</span>
        </a>
        <a
          href="https://rikkahub.rerere.me"
          target="_blank"
          rel="noreferrer"
          className="flex items-center gap-3 px-4 py-3 hover:bg-accent/50"
        >
          <Globe className="size-4 text-muted-foreground" />
          <span className="flex-1 text-sm">{t("settings_page.about_website")}</span>
        </a>
      </div>

      <div className="space-y-1 rounded-xl border border-border bg-card px-4 py-3 text-xs text-muted-foreground">
        <div>UA: {navigator.userAgent}</div>
        <div>Platform: {navigator.platform}</div>
      </div>
    </SettingsPageShell>
  );
}
