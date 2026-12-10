import * as React from "react";

import { toast } from "sonner";
import { useTranslation } from "react-i18next";

import { MenuGroup, SettingsPageShell } from "~/components/settings/menu";
import { SwitchRow, TextFieldRow } from "~/lib/assistant-editor";
import { patchErrorMessage, patchSettings } from "~/lib/settings-patch";
import { useSettingsStore } from "~/stores";
import { Button } from "~/components/ui/button";

type StationConfigDraft = {
  enabled: boolean;
  baseUrl: string;
  token: string;
};

function readStationConfig(settings: Record<string, unknown> | null): StationConfigDraft {
  const raw = settings?.stationConfig as
    | { enabled?: boolean; baseUrl?: string; token?: string }
    | undefined;
  return {
    enabled: Boolean(raw?.enabled),
    baseUrl: raw?.baseUrl ?? "",
    token: raw?.token ?? "",
  };
}

export default function SettingsAccountPage() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const [draft, setDraft] = React.useState<StationConfigDraft>(() =>
    readStationConfig(settings as Record<string, unknown> | null),
  );
  const [saving, setSaving] = React.useState(false);

  const save = async () => {
    setSaving(true);
    try {
      await patchSettings({
        stationConfig: {
          enabled: draft.enabled,
          baseUrl: draft.baseUrl.trim().replace(/\/+$/, ""),
          token: draft.token.trim(),
        },
      });
      toast.success(t("settings_page.account_saved_restart"));
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    } finally {
      setSaving(false);
    }
  };

  return (
    <SettingsPageShell title={t("settings_page.account_title")}>
      <MenuGroup>
        <SwitchRow
          label={t("settings_page.account_enabled")}
          description={t("settings_page.account_enabled_desc")}
          checked={draft.enabled}
          onCheckedChange={(enabled) => setDraft((prev) => ({ ...prev, enabled }))}
        />
      </MenuGroup>

      <MenuGroup>
        <TextFieldRow
          label={t("settings_page.account_base_url")}
          value={draft.baseUrl}
          placeholder="http://192.168.1.5:19080"
          onDraftChange={(baseUrl) => setDraft((prev) => ({ ...prev, baseUrl }))}
          onCommit={() => undefined}
        />
        <TextFieldRow
          label={t("settings_page.account_token")}
          value={draft.token}
          placeholder="lw_..."
          onDraftChange={(token) => setDraft((prev) => ({ ...prev, token }))}
          onCommit={() => undefined}
        />
      </MenuGroup>

      <div className="flex items-center justify-end gap-2 px-1">
        <Button size="sm" onClick={() => void save()} disabled={saving}>
          {t("settings_page.save")}
        </Button>
      </div>
    </SettingsPageShell>
  );
}
