import * as React from "react";

import { CloudUpload, Download, PlugZap, RefreshCw, Upload } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { SettingsPageShell } from "~/components/settings/menu";
import { SettingsSelect } from "~/components/settings/controls";
import { SwipeTrack, useSwipeTabs } from "~/components/settings/swipe-track";
import { Button } from "~/components/ui/button";
import { Switch } from "~/components/ui/switch";
import { SwitchRow } from "~/lib/assistant-editor";
import { patchErrorMessage, patchSettings } from "~/lib/settings-patch";
import { confirmDialog } from "~/components/dialog-service";
import api from "~/services/api";
import { useSettingsStore } from "~/stores";
import type { BackupItemConfig } from "~/types";
import { motion } from "motion/react";

// WebDAV 仅在 LW 终端模式下提供；S3 备份整条链路已移除
type BackupTabId = "webdav" | "local" | "reminder";

const INTERVAL_OPTIONS = [1, 3, 7, 14, 30];

export default function SettingsBackupPage() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  // LW 终端模式判定：settings 顶层 stationConfig.enabled（无热切换，LW ONLY 下不露出 WebDAV）
  const terminalMode = Boolean(
    (settings?.stationConfig as { enabled?: boolean } | undefined)?.enabled,
  );
  const tabs: BackupTabId[] = terminalMode
    ? ["webdav", "local", "reminder"]
    : ["local", "reminder"];
  // 默认落在第一个栏目：终端模式下 = LONGWAVE SYNC（webdav），否则 = 本地
  const [tab, setTab] = React.useState<BackupTabId | null>(null);
  const activeTab: BackupTabId = tab && tabs.includes(tab) ? tab : tabs[0];
  const swipe = useSwipeTabs({
    count: tabs.length,
    active: tabs.indexOf(activeTab),
    onSwipe: (next) => setTab(tabs[next]),
  });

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
      <div className="flex gap-8 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {tabs.map((tabId) => (
          <button
            key={tabId}
            type="button"
            className={
              "relative shrink-0 whitespace-nowrap px-3 py-2 text-sm transition-colors " +
              (activeTab === tabId
                ? "text-foreground"
                : "text-muted-foreground hover:text-foreground")
            }
            onClick={() => setTab(tabId)}
          >
            {t(`settings_page.backup_tab_${tabId}`)}
            {activeTab === tabId && (
              <motion.span
                layoutId="tab-underline-backup"
                className="absolute inset-x-1 bottom-0 h-[2px] rounded-full bg-primary"
                transition={{ type: "spring", stiffness: 550, damping: 42 }}
              />
            )}
          </button>
        ))}
      </div>

      <SwipeTrack swipe={swipe}>
        {tabs.map((tabId) => {
          if (tabId === "webdav") {
            return (
              <LongwaveSyncPanel
                config={settings.webDavConfig ?? {}}
                stationBaseUrl={(
                  (settings.stationConfig as { baseUrl?: string } | undefined)?.baseUrl ?? ""
                ).trim()}
                onPatch={(fields) =>
                  void patch({ webDavConfig: { ...settings.webDavConfig, ...fields } })
                }
              />
            );
          }
          if (tabId === "local") return <LocalBackupCard />;
          return (
            <div className="space-y-1">
              <SwitchRow
                label={t("settings_page.backup_reminder_enabled")}
                description={t("settings_page.backup_reminder_enabled_desc")}
                checked={Boolean(settings.backupReminderConfig?.enabled)}
                onCheckedChange={(checked) =>
                  void patch({
                    backupReminderConfig: {
                      ...settings.backupReminderConfig,
                      enabled: checked,
                    },
                  })
                }
              />
              <div className="flex items-center justify-between px-4 py-3">
                <span className="text-sm">{t("settings_page.backup_reminder_interval")}</span>
                <SettingsSelect
                  value={String(settings.backupReminderConfig?.intervalDays ?? 7)}
                  options={INTERVAL_OPTIONS.map((days) => ({
                    value: String(days),
                    label: t("settings_page.backup_days", { count: days }),
                  }))}
                  onChange={(value) =>
                    void patch({
                      backupReminderConfig: {
                        ...settings.backupReminderConfig,
                        intervalDays: Number(value),
                      },
                    })
                  }
                />
              </div>
              <div className="px-4 py-3 text-sm text-muted-foreground">
                {t("settings_page.backup_last_time")}:{" "}
                {settings.backupReminderConfig?.lastBackupTime
                  ? new Date(settings.backupReminderConfig.lastBackupTime).toLocaleString()
                  : t("settings_page.backup_never")}
              </div>
            </div>
          );
        })}
      </SwipeTrack>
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
    if (
      !(await confirmDialog({
        title: t("settings_page.backup_local_import_confirm"),
        destructive: true,
      }))
    )
      return;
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
      <div className="space-y-1">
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
            {busy === "export"
              ? t("settings_page.backup_local_exporting")
              : t("settings_page.backup_local_export")}
          </Button>
          <Button
            variant="secondary"
            disabled={busy !== null}
            onClick={() => fileInputRef.current?.click()}
          >
            <Upload className="size-4" />
            {busy === "import"
              ? t("settings_page.backup_local_importing")
              : t("settings_page.backup_local_import")}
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

/** Longwave Sync：终端形态下的 station 同步面板。
 *  路径仅限 station（地址取账户页的 baseUrl，不给手输），账号体系自带认证（无账密项），
 *  只留「备份内容」与「同步间隔」两组选项。后端在 M6 落地，此处先把 UI 定下来。 */
const SYNC_ITEMS = ["SETTINGS", "CONVERSATIONS", "FILES"] as const;
const SYNC_INTERVALS = [0, 0.5, 5, 15, 30, 60] as const; // 分钟，0 = 仅手动，0.5 = 30 秒

function normalizeSyncItems(items: unknown): string[] {
  const list = Array.isArray(items) ? items.map((item) => String(item)) : null;
  // 兼容旧 WebDAV 表单的 DATABASE/FILES 口径：DATABASE 覆盖 settings + conversations
  const mapped = (list ?? [...SYNC_ITEMS]).flatMap((item) =>
    item === "DATABASE" ? ["SETTINGS", "CONVERSATIONS"] : [item],
  );
  const valid = mapped.filter((item) => (SYNC_ITEMS as readonly string[]).includes(item));
  return valid.length > 0 ? Array.from(new Set(valid)) : [...SYNC_ITEMS];
}

function LongwaveSyncPanel({
  config,
  stationBaseUrl,
  onPatch,
}: {
  config: BackupItemConfig;
  stationBaseUrl: string;
  onPatch: (fields: Record<string, unknown>) => void;
}) {
  const { t } = useTranslation();
  const items = normalizeSyncItems(config.items);
  // 未设置时与引擎默认一致：30 秒（0.5 分钟）
  const interval = Number(config.syncIntervalMinutes ?? 0.5);
  const ready = stationBaseUrl.length > 0;

  // B（Buliugu）：状态轮询上提——「备份内容」按项行的上次同步时间与下方状态面板
  // 共用同一份 sync/status（5 秒轮询；探不到就不再轮，避免刷 404）。
  const [status, setStatus] = React.useState<SyncStatus | null>(null);
  const refreshStatus = React.useCallback(async () => {
    try {
      setStatus(await api.get<SyncStatus>("sync/status"));
      return true;
    } catch {
      return false;
    }
  }, []);
  React.useEffect(() => {
    let cancelled = false;
    let id: number | null = null;
    void refreshStatus().then((ok) => {
      if (cancelled || !ok) return;
      id = window.setInterval(() => void refreshStatus(), 5000);
    });
    return () => {
      cancelled = true;
      if (id !== null) window.clearInterval(id);
    };
  }, [refreshStatus]);

  return (
    <div className="space-y-1">
      <SwitchRow
        label={t("settings_page.backup_sync_enabled")}
        description={
          ready
            ? t("settings_page.backup_sync_enabled_desc")
            : t("settings_page.backup_sync_target_unset")
        }
        checked={Boolean(config.liveSyncEnabled) && ready}
        disabled={!ready}
        onCheckedChange={(checked) => onPatch({ liveSyncEnabled: checked })}
      />

      <div className="flex items-center justify-between gap-4 px-4 py-3">
        <span className="shrink-0 text-sm text-muted-foreground">
          {t("settings_page.backup_sync_target")}
        </span>
        <span className="truncate font-mono text-sm">{ready ? stationBaseUrl : "-"}</span>
      </div>

      <div className="px-4 py-3">
        <div className="mb-1 text-sm text-muted-foreground">{t("settings_page.backup_items")}</div>
        {SYNC_ITEMS.map((item) => {
          const selected = items.includes(item);
          const lastAt = status?.itemLastSyncAt?.[item] ?? null;
          return (
            <div key={item} className="flex items-center justify-between gap-3 py-2.5">
              <div className="min-w-0">
                <div className="text-sm">{t(`settings_page.backup_sync_item_${item}`)}</div>
                <div className="mt-0.5 text-xs text-muted-foreground">
                  {lastAt
                    ? t("settings_page.backup_sync_item_last", {
                        time: new Date(lastAt).toLocaleString(),
                      })
                    : t("settings_page.backup_sync_item_never")}
                </div>
              </div>
              <Switch
                checked={selected}
                disabled={!ready}
                onCheckedChange={(checked) =>
                  onPatch({
                    items: checked ? [...items, item] : items.filter((x) => x !== item),
                  })
                }
              />
            </div>
          );
        })}
      </div>

      <div className="flex items-center justify-between px-4 py-3">
        <span className="text-sm">{t("settings_page.backup_sync_interval")}</span>
        <SettingsSelect
          value={String(interval)}
          disabled={!ready}
          options={SYNC_INTERVALS.map((minutes) => ({
            value: String(minutes),
            label:
              minutes === 0
                ? t("settings_page.backup_sync_interval_manual")
                : minutes < 1
                  ? t("settings_page.backup_sync_seconds", { count: Math.round(minutes * 60) })
                  : t("settings_page.backup_sync_minutes", { count: minutes }),
          }))}
          onChange={(value) => onPatch({ syncIntervalMinutes: Number(value) })}
        />
      </div>

      <LiveSyncPanel
        enabled={Boolean(config.liveSyncEnabled) && ready}
        configured={ready}
        status={status}
        onRefreshStatus={refreshStatus}
      />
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
  /** B（Buliugu）：各功能项上次对象传输时间（epoch ms）；从未传输过 = 缺键 */
  itemLastSyncAt?: Partial<Record<"SETTINGS" | "CONVERSATIONS" | "FILES", number>>;
};

/** station 同步状态面板：状态探测 + 测试/立即同步。
 *  B（Buliugu）：status 与轮询上提到 LongwaveSyncPanel（备份内容按项行共用同一份
 *  sync/status）；test/run 结束后调 onRefreshStatus 立即刷一次。 */
function LiveSyncPanel({
  enabled,
  configured,
  status,
  onRefreshStatus,
}: {
  enabled: boolean;
  configured: boolean;
  status: SyncStatus | null;
  onRefreshStatus: () => Promise<boolean>;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = React.useState<"test" | "run" | null>(null);

  const onTest = async () => {
    setBusy("test");
    try {
      await api.post("sync/test");
      toast.success(t("settings_page.backup_live_sync_test_success"));
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.backup_live_sync_test_failed")));
    } finally {
      setBusy(null);
      void onRefreshStatus();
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
      void onRefreshStatus();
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
      <div className="px-4 py-3 text-sm">
        <span className={phaseColor}>
          {status
            ? t(`settings_page.backup_live_sync_phase_${phase}`, status.phase)
            : t("settings_page.backup_sync_not_wired")}
        </span>
        {status && (
          <span className="text-muted-foreground">
            {" · "}
            {t("settings_page.backup_live_sync_last")}
            {": "}
            {status.lastSyncAt
              ? new Date(status.lastSyncAt).toLocaleString()
              : t("settings_page.backup_live_sync_never")}
          </span>
        )}
        {status?.lastError && phase === "error" && (
          <div className="mt-1 break-all text-xs text-red-500">{status.lastError}</div>
        )}
      </div>
      <div className="flex gap-2 px-4 py-3">
        <Button
          variant="secondary"
          size="sm"
          disabled={busy !== null || !configured}
          onClick={() => void onTest()}
        >
          <PlugZap className="size-4" />
          {t("settings_page.backup_live_sync_test")}
        </Button>
        <Button size="sm" disabled={busy !== null || !enabled} onClick={() => void onRun()}>
          {busy === "run" ? (
            <RefreshCw className="size-4 animate-spin" />
          ) : (
            <CloudUpload className="size-4" />
          )}
          {busy === "run"
            ? t("settings_page.backup_live_sync_running")
            : t("settings_page.backup_live_sync_run")}
        </Button>
      </div>
    </>
  );
}
