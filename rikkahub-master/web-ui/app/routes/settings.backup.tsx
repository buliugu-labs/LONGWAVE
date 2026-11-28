import * as React from "react";

import { CloudUpload, Download, PlugZap, RefreshCw, Upload } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { SettingsPageShell } from "~/components/settings/menu";
import { Button } from "~/components/ui/button";
import { SwitchRow } from "~/lib/assistant-editor";
import { patchErrorMessage, patchSettings } from "~/lib/settings-patch";
import api from "~/services/api";
import { useSettingsStore } from "~/stores";
import type { BackupItemConfig } from "~/types";
import { Input } from "~/components/ui/input";

type BackupTabId = "webdav" | "local" | "s3" | "reminder";

const BACKUP_TABS: BackupTabId[] = ["webdav", "local", "s3", "reminder"];

const BACKUP_ITEMS = ["DATABASE", "FILES"] as const;
const INTERVAL_OPTIONS = [1, 3, 7, 14, 30];

export default function SettingsBackupPage() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const [tab, setTab] = React.useState<BackupTabId>("webdav");

  if (!settings) return null;

  const patch = async (fields: Record<string, unknown>) => {
    try {
      await patchSettings(fields);
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  return (
    <SettingsPageShell title={t("settings_page.entry_backup")}>
      <div className="flex gap-1 rounded-xl border border-border bg-card p-1">
        {BACKUP_TABS.map((tabId) => (
          <button
            key={tabId}
            type="button"
            className={
              "flex-1 rounded-lg px-2 py-1.5 text-sm transition-colors " +
              (tab === tabId
                ? "bg-primary text-primary-foreground"
                : "text-muted-foreground hover:bg-accent")
            }
            onClick={() => setTab(tabId)}
          >
            {t(`settings_page.backup_tab_${tabId}`)}
          </button>
        ))}
      </div>

      {tab === "local" && <LocalBackupCard />}

      {tab === "webdav" && (
        <ConfigCard
          config={settings.webDavConfig ?? {}}
          textFields={["url", "username", "password", "path"]}
          passwordFields={["password"]}
          onPatch={(fields) => void patch({ webDavConfig: { ...(settings.webDavConfig ?? {}), ...fields } })}
          footer={
            <LiveSyncPanel
              enabled={Boolean(settings.webDavConfig?.liveSyncEnabled)}
              onToggle={(checked) =>
                void patch({ webDavConfig: { ...(settings.webDavConfig ?? {}), liveSyncEnabled: checked } })
              }
            />
          }
        />
      )}

      {tab === "s3" && (
        <ConfigCard
          config={settings.s3Config ?? {}}
          textFields={["endpoint", "accessKeyId", "secretAccessKey", "bucket", "region"]}
          passwordFields={["secretAccessKey"]}
          boolFields={["pathStyle"]}
          onPatch={(fields) => void patch({ s3Config: { ...(settings.s3Config ?? {}), ...fields } })}
        />
      )}

      {tab === "reminder" && (
        <div className="space-y-2 rounded-xl border border-border bg-card divide-y divide-border">
          <SwitchRow
            label={t("settings_page.backup_reminder_enabled")}
            description={t("settings_page.backup_reminder_enabled_desc")}
            checked={Boolean(settings.backupReminderConfig?.enabled)}
            onCheckedChange={(checked) =>
              void patch({
                backupReminderConfig: { ...(settings.backupReminderConfig ?? {}), enabled: checked },
              })
            }
          />
          <div className="flex items-center justify-between px-4 py-3">
            <span className="text-sm">{t("settings_page.backup_reminder_interval")}</span>
            <select
              className="h-9 rounded-lg border border-input bg-transparent px-3 text-sm"
              value={String(settings.backupReminderConfig?.intervalDays ?? 7)}
              onChange={(event) =>
                void patch({
                  backupReminderConfig: {
                    ...(settings.backupReminderConfig ?? {}),
                    intervalDays: Number(event.target.value),
                  },
                })
              }
            >
              {INTERVAL_OPTIONS.map((days) => (
                <option key={days} value={days}>
                  {t("settings_page.backup_days", { count: days })}
                </option>
              ))}
            </select>
          </div>
          <div className="px-4 py-3 text-sm text-muted-foreground">
            {t("settings_page.backup_last_time")}:{" "}
            {settings.backupReminderConfig?.lastBackupTime
              ? new Date(settings.backupReminderConfig.lastBackupTime).toLocaleString()
              : t("settings_page.backup_never")}
          </div>
        </div>
      )}
    </SettingsPageShell>
  );
}

/** 本地备份：导出为 zip 下载 / 导入 zip 后暂存，重启应用完成恢复 */
function LocalBackupCard() {
  const { t } = useTranslation();
  const [includeDatabase, setIncludeDatabase] = React.useState(true);
  const [includeFiles, setIncludeFiles] = React.useState(true);
  const [busy, setBusy] = React.useState<"export" | "import" | null>(null);
  const [pendingRestore, setPendingRestore] = React.useState(false);
  const fileInputRef = React.useRef<HTMLInputElement>(null);

  React.useEffect(() => {
    api
      .get<{ pendingRestore: boolean }>("backup/status")
      .then((response) => setPendingRestore(response.pendingRestore))
      .catch(() => {});
  }, []);

  const onExport = async () => {
    setBusy("export");
    try {
      const { blob, filename } = await api.postBlob(
        "backup/export",
        { includeDatabase, includeFiles },
        { timeout: false },
      );
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download = filename ?? "rikkahub-backup.zip";
      anchor.click();
      URL.revokeObjectURL(url);
      toast.success(t("settings_page.backup_local_export_success"));
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    } finally {
      setBusy(null);
    }
  };

  const onFileChosen = async (file: File | undefined) => {
    if (!file) return;
    if (!window.confirm(t("settings_page.backup_local_import_confirm"))) return;
    setBusy("import");
    try {
      const form = new FormData();
      form.append("includeDatabase", String(includeDatabase));
      form.append("includeFiles", String(includeFiles));
      form.append("file", file, file.name);
      await api.postMultipart("backup/import", form, { timeout: false });
      setPendingRestore(true);
      toast.success(t("settings_page.backup_local_import_success"));
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    } finally {
      setBusy(null);
      if (fileInputRef.current) fileInputRef.current.value = "";
    }
  };

  return (
    <div className="space-y-2">
      {pendingRestore && (
        <div className="rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-3 text-sm text-amber-600 dark:text-amber-400">
          {t("settings_page.backup_local_pending_restore")}
        </div>
      )}
      <div className="space-y-2 rounded-xl border border-border bg-card divide-y divide-border">
        <div className="px-4 py-3 text-sm text-muted-foreground">
          {t("settings_page.backup_local_desc")}
        </div>
        <SwitchRow
          label={t("settings_page.backup_item_DATABASE")}
          checked={includeDatabase}
          onCheckedChange={setIncludeDatabase}
        />
        <SwitchRow
          label={t("settings_page.backup_item_FILES")}
          checked={includeFiles}
          onCheckedChange={setIncludeFiles}
        />
        <div className="flex gap-2 px-4 py-3">
          <Button disabled={busy !== null} onClick={() => void onExport()}>
            <Download className="size-4" />
            {busy === "export" ? t("settings_page.backup_local_exporting") : t("settings_page.backup_local_export")}
          </Button>
          <Button
            variant="secondary"
            disabled={busy !== null}
            onClick={() => fileInputRef.current?.click()}
          >
            <Upload className="size-4" />
            {busy === "import" ? t("settings_page.backup_local_importing") : t("settings_page.backup_local_import")}
          </Button>
          <input
            ref={fileInputRef}
            type="file"
            accept="application/zip,.zip"
            className="hidden"
            onChange={(event) => void onFileChosen(event.target.files?.[0])}
          />
        </div>
      </div>
    </div>
  );
}

/** 通用远程存储配置卡片（对应安卓端 s3ConnectionItems / WebDAV 表单） */
function ConfigCard({
  config,
  textFields,
  passwordFields = [],
  boolFields = [],
  onPatch,
  footer,
}: {
  config: BackupItemConfig;
  textFields: string[];
  passwordFields?: string[];
  boolFields?: string[];
  onPatch: (fields: Record<string, unknown>) => void;
  footer?: React.ReactNode;
}) {
  const { t } = useTranslation();
  const items = (config.items as string[] | undefined) ?? [...BACKUP_ITEMS];

  return (
    <div className="space-y-2 rounded-xl border border-border bg-card divide-y divide-border">
      {textFields.map((field) => (
        <div key={field} className="flex items-center justify-between gap-4 px-4 py-2.5">
          <span className="shrink-0 text-sm text-muted-foreground">
            {t(`settings_page.backup_field_${field}`, field)}
          </span>
          <Input
            type={passwordFields.includes(field) ? "password" : "text"}
            className="max-w-72"
            defaultValue={String(config[field] ?? "")}
            key={`${field}-${String(config[field] ?? "")}`}
            onBlur={(event) => {
              if (event.target.value !== String(config[field] ?? "")) {
                onPatch({ [field]: event.target.value });
              }
            }}
          />
        </div>
      ))}
      {boolFields.map((field) => (
        <SwitchRow
          key={field}
          label={t(`settings_page.backup_field_${field}`, field)}
          checked={Boolean(config[field])}
          onCheckedChange={(checked) => onPatch({ [field]: checked })}
        />
      ))}
      <div className="px-4 py-3">
        <div className="mb-2 text-sm text-muted-foreground">{t("settings_page.backup_items")}</div>
        <div className="flex gap-2">
          {BACKUP_ITEMS.map((item) => {
            const selected = items.includes(item);
            return (
              <button
                key={item}
                type="button"
                className={
                  "rounded-full border px-3 py-1 text-xs transition-colors " +
                  (selected
                    ? "border-primary bg-primary text-primary-foreground"
                    : "border-border text-muted-foreground hover:bg-accent")
                }
                onClick={() =>
                  onPatch({
                    items: selected ? items.filter((x) => x !== item) : [...items, item],
                  })
                }
              >
                {t(`settings_page.backup_item_${item}`, item)}
              </button>
            );
          })}
        </div>
      </div>
      {footer ?? (
        <div className="px-4 py-3 text-xs text-muted-foreground">
          {t("settings_page.backup_remote_placeholder")}
        </div>
      )}
    </div>
  );
}

type SyncStatus = {
  phase: string;
  lastSyncAt: number | null;
  lastError: string | null;
  pushedObjects: number;
  pulledObjects: number;
  manifestRevision: number | null;
};

/** WebDAV 实时同步面板：开关 + 状态轮询 + 测试/立即同步 */
function LiveSyncPanel({ enabled, onToggle }: { enabled: boolean; onToggle: (checked: boolean) => void }) {
  const { t } = useTranslation();
  const [status, setStatus] = React.useState<SyncStatus | null>(null);
  const [busy, setBusy] = React.useState<"test" | "run" | null>(null);

  const refresh = React.useCallback(async () => {
    try {
      setStatus(await api.get<SyncStatus>("sync/status"));
    } catch {
      // sync service 未挂载时静默
    }
  }, []);

  React.useEffect(() => {
    void refresh();
    const id = window.setInterval(() => void refresh(), 5000);
    return () => window.clearInterval(id);
  }, [refresh]);

  const onTest = async () => {
    setBusy("test");
    try {
      await api.post("sync/test");
      toast.success(t("settings_page.backup_live_sync_test_success"));
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.backup_live_sync_test_failed")));
    } finally {
      setBusy(null);
      void refresh();
    }
  };

  const onRun = async () => {
    setBusy("run");
    try {
      const result = await api.post<{ pushed: number; pulled: number; deleted: number }>(
        "sync/run",
        undefined,
        { timeout: false },
      );
      toast.success(
        t("settings_page.backup_live_sync_run_result", {
          pushed: result.pushed,
          pulled: result.pulled,
          deleted: result.deleted,
        }),
      );
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.backup_live_sync_run_failed")));
    } finally {
      setBusy(null);
      void refresh();
    }
  };

  const phase = status?.phase?.toLowerCase() ?? "disabled";
  const phaseColor =
    phase === "error"
      ? "text-red-500"
      : phase === "syncing"
        ? "text-primary"
        : phase === "idle"
          ? "text-green-600 dark:text-green-400"
          : "text-muted-foreground";

  return (
    <>
      <SwitchRow
        label={t("settings_page.backup_live_sync_enabled")}
        description={t("settings_page.backup_live_sync_enabled_desc")}
        checked={enabled}
        onCheckedChange={onToggle}
      />
      <div className="px-4 py-3 text-sm">
        <span className={phaseColor}>
          {t(`settings_page.backup_live_sync_phase_${phase}`, status?.phase ?? "-")}
        </span>
        <span className="text-muted-foreground">
          {" · "}
          {t("settings_page.backup_live_sync_last")}
          {": "}
          {status?.lastSyncAt
            ? new Date(status.lastSyncAt).toLocaleString()
            : t("settings_page.backup_live_sync_never")}
        </span>
        {status?.lastError && phase === "error" && (
          <div className="mt-1 break-all text-xs text-red-500">{status.lastError}</div>
        )}
      </div>
      <div className="flex gap-2 px-4 py-3">
        <Button variant="secondary" size="sm" disabled={busy !== null} onClick={() => void onTest()}>
          <PlugZap className="size-4" />
          {t("settings_page.backup_live_sync_test")}
        </Button>
        <Button size="sm" disabled={busy !== null || !enabled} onClick={() => void onRun()}>
          {busy === "run" ? (
            <RefreshCw className="size-4 animate-spin" />
          ) : (
            <CloudUpload className="size-4" />
          )}
          {busy === "run" ? t("settings_page.backup_live_sync_running") : t("settings_page.backup_live_sync_run")}
        </Button>
      </div>
    </>
  );
}
