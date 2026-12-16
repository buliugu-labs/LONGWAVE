import * as React from "react";

import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { Check, HardDrive, Radio } from "lucide-react";

import { MenuGroup, SettingsPageShell } from "~/components/settings/menu";
import { TextFieldRow } from "~/lib/assistant-editor";
import { patchErrorMessage, patchSettings } from "~/lib/settings-patch";
import { useSettingsStore } from "~/stores";
import { Button } from "~/components/ui/button";
import api from "~/services/api";

type StationConfigDraft = {
  enabled: boolean;
  baseUrl: string;
  token: string;
};

/** 工作模式二选一：终端（stationConfig.enabled=true）/ ONLY（纯本地）。 */
const WORK_MODES: Array<{
  enabled: boolean;
  icon: React.ComponentType<{ className?: string }>;
  labelKey: string;
  descKey: string;
}> = [
  {
    enabled: true,
    icon: Radio,
    labelKey: "settings_page.mode_terminal",
    descKey: "settings_page.mode_terminal_desc",
  },
  {
    enabled: false,
    icon: HardDrive,
    labelKey: "settings_page.mode_only",
    descKey: "settings_page.mode_only_desc",
  },
];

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
  // 整页直达本路由时挂载瞬间 settings 可能还没从 SSE 到，draft 会拿空值；
  // 等首次快照到达后再水合一次（用户尚未编辑，直接覆盖安全）
  const hydratedRef = React.useRef(false);
  React.useEffect(() => {
    if (hydratedRef.current || !settings) return;
    hydratedRef.current = true;
    setDraft(readStationConfig(settings as Record<string, unknown> | null));
  }, [settings]);
  const [saving, setSaving] = React.useState(false);
  const [testing, setTesting] = React.useState(false);
  const [testOk, setTestOk] = React.useState<string | null>(null);
  const [testError, setTestError] = React.useState<string | null>(null);

  const testConnection = async () => {
    setTesting(true);
    setTestOk(null);
    setTestError(null);
    try {
      const res = await api.post<{ ok: boolean; providers: number }>("station/test", {
        baseUrl: draft.baseUrl.trim(),
        token: draft.token.trim(),
      });
      setTestOk(t("settings_page.account_test_ok", { count: res.providers }));
    } catch (error) {
      setTestError(error instanceof Error ? error.message : String(error));
    } finally {
      setTesting(false);
    }
  };

  const save = async () => {
    setSaving(true);
    try {
      const next = {
        enabled: draft.enabled,
        baseUrl: draft.baseUrl.trim().replace(/\/+$/, ""),
        token: draft.token.trim(),
      };
      const previous = readStationConfig(settings as Record<string, unknown> | null);
      const wasConfigured =
        previous.enabled && Boolean(previous.baseUrl.trim()) && Boolean(previous.token.trim());
      const newlyConfigured =
        next.enabled && Boolean(next.baseUrl) && Boolean(next.token) && !wasConfigured;
      const fields: Record<string, unknown> = { stationConfig: next };
      if (newlyConfigured) {
        // 第一次登录电台账号：自动启用 Longwave Sync，后端检测配置变化立即同步
        fields.webDavConfig = { ...settings?.webDavConfig, liveSyncEnabled: true };
      }
      await patchSettings(fields);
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
        <div className="px-4 pt-3 text-sm font-medium">{t("settings_page.mode_label")}</div>
        <div className="flex flex-col gap-2 px-4 pt-2">
          {WORK_MODES.map((option) => {
            const selected = draft.enabled === option.enabled;
            const Icon = option.icon;
            return (
              <button
                key={option.labelKey}
                type="button"
                aria-pressed={selected}
                onClick={() => setDraft((prev) => ({ ...prev, enabled: option.enabled }))}
                className={
                  "flex w-full items-start gap-3 rounded-card border p-3 text-left transition-colors " +
                  (selected ? "border-primary bg-accent/60" : "border-border hover:bg-accent/40")
                }
              >
                <Icon className="mt-0.5 size-4 shrink-0" />
                <span className="min-w-0 flex-1">
                  <span className="flex items-center justify-between gap-2">
                    <span className="text-sm font-medium">{t(option.labelKey)}</span>
                    <Check
                      className={
                        selected ? "size-4 shrink-0 text-primary" : "size-4 shrink-0 opacity-0"
                      }
                    />
                  </span>
                  <span className="mt-0.5 block text-xs leading-relaxed text-muted-foreground">
                    {t(option.descKey)}
                  </span>
                </span>
              </button>
            );
          })}
        </div>
        <div className="px-4 py-2 text-xs leading-relaxed text-muted-foreground">
          {t("settings_page.mode_restart_hint")}
        </div>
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
        <div className="px-4 pb-2 text-xs leading-relaxed text-muted-foreground">
          {t("settings_page.account_hint")}
        </div>
      </MenuGroup>

      {(testOk || testError) && (
        <div
          className={
            "rounded-md px-3 py-2 text-xs leading-relaxed break-words " +
            (testOk
              ? "bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
              : "bg-destructive/10 text-destructive")
          }
        >
          {testOk ?? testError}
        </div>
      )}

      <div className="flex items-center justify-end gap-2 px-1">
        <Button
          size="sm"
          variant="outline"
          onClick={() => void testConnection()}
          disabled={testing || saving}
        >
          {testing ? t("settings_page.account_testing") : t("settings_page.account_test")}
        </Button>
        <Button size="sm" onClick={() => void save()} disabled={saving || testing}>
          {t("settings_page.save")}
        </Button>
      </div>
    </SettingsPageShell>
  );
}
