import { ArrowLeft, Bot, Database, Globe, Info, MessagesSquare, Mic, Palette, Server, Settings2, SlidersHorizontal } from "lucide-react";
import { Link } from "react-router";
import { useTranslation } from "react-i18next";

import { Button } from "~/components/ui/button";
import { MenuGroup, MenuLink } from "~/components/settings/menu";

export function meta() {
  return [{ title: "RikkaHub Settings" }];
}

export default function SettingsPage() {
  const { t } = useTranslation();

  return (
    <div className="mx-auto min-h-svh w-full max-w-3xl px-4 py-6">
      <div className="mb-6 flex items-center gap-2">
        <Button variant="ghost" size="icon" asChild aria-label={t("settings_page.back")}>
          <Link to="/">
            <ArrowLeft className="size-4" />
          </Link>
        </Button>
        <h1 className="text-2xl font-semibold">{t("settings_page.title")}</h1>
      </div>

      <div className="space-y-6">
        <MenuGroup title={t("settings_page.group_models")}>
          <MenuLink
            to="/settings/providers"
            icon={Server}
            title={t("settings_page.entry_providers")}
            description={t("settings_page.entry_providers_desc")}
          />
          <MenuLink
            to="/settings/models"
            icon={SlidersHorizontal}
            title={t("settings_page.entry_models")}
            description={t("settings_page.entry_models_desc")}
          />
          <MenuLink
            to="/settings/search"
            icon={Globe}
            title={t("settings_page.entry_search")}
            description={t("settings_page.entry_search_desc")}
          />
          <MenuLink
            to="/settings/speech"
            icon={Mic}
            title={t("settings_page.entry_speech")}
            description={t("settings_page.entry_speech_desc")}
          />
        </MenuGroup>

        <MenuGroup title={t("settings_page.group_assistants")}>
          <MenuLink
            to="/settings/assistants"
            icon={Bot}
            title={t("settings_page.entry_assistants")}
            description={t("settings_page.entry_assistants_desc")}
          />
        </MenuGroup>

        <MenuGroup title={t("settings_page.group_data")}>
          <MenuLink
            to="/settings/backup"
            icon={Database}
            title={t("settings_page.entry_backup")}
            description={t("settings_page.entry_backup_desc")}
          />
          <MenuLink
            to="/settings/theme"
            icon={Palette}
            title={t("settings_page.entry_theme")}
            description={t("settings_page.entry_theme_desc")}
          />
          <MenuLink
            to="/settings/prefs"
            icon={Settings2}
            title={t("settings_page.entry_prefs")}
            description={t("settings_page.entry_prefs_desc")}
          />
          <MenuLink
            to="/settings/about"
            icon={Info}
            title={t("settings_page.entry_about")}
            description={t("settings_page.entry_about_desc")}
          />
        </MenuGroup>

        <div className="flex items-center justify-center gap-2 pt-2 text-xs text-muted-foreground">
          <MessagesSquare className="size-3.5" />
          RikkaHub · JVM Desktop
        </div>
      </div>
    </div>
  );
}
