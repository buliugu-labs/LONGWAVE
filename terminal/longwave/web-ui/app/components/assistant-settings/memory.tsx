import * as React from "react";

import { BookOpenText, Brain, Loader2, Pencil, Plus, Sparkles, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { SettingGroup } from "~/components/assistant-settings/shell";
import { SwipeTrack, useSwipeTabs } from "~/components/settings/swipe-track";
import { Button } from "~/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";
import { Input } from "~/components/ui/input";
import { Textarea } from "~/components/ui/textarea";
import { NumberFieldRow, SwitchRow, type AssistantEditorApi } from "~/lib/assistant-editor";
import { patchErrorMessage } from "~/lib/settings-patch";
import api from "~/services/api";
import { motion } from "motion/react";
import type {
  AssistantProfile,
  MemoryConsolidationStatusDto,
  MemoryFileDetailDto,
  MemoryFileSummaryDto,
  MemoryFilesResponseDto,
} from "~/types";

type MemoryTabId = "files" | "settings";

export function AssistantMemorySection({ editor }: { editor: AssistantEditorApi }) {
  const { t } = useTranslation();
  const assistant = editor.assistant;
  const [tab, setTab] = React.useState<MemoryTabId>("files");
  const swipe = useSwipeTabs({
    count: 2,
    active: tab === "files" ? 0 : 1,
    onSwipe: (next) => setTab(next === 0 ? "files" : "settings"),
  });

  if (!assistant) return null;
  const update = (fields: Partial<AssistantProfile>) => editor.patchAndSave(fields);
  const enableMemory = Boolean(assistant.enableMemory);

  return (
    <>
      <div className="flex gap-8 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {(["files", "settings"] as MemoryTabId[]).map((tabId) => (
          <button
            key={tabId}
            type="button"
            className={
              "relative shrink-0 whitespace-nowrap px-3 py-2 text-sm transition-colors " +
              (tab === tabId ? "text-foreground" : "text-muted-foreground hover:text-foreground")
            }
            onClick={() => setTab(tabId)}
          >
            {t(`assistant_page.memory_tab_${tabId}`)}
            {tab === tabId && (
              <motion.span
                layoutId="tab-underline-memory"
                className="absolute inset-x-1 bottom-0 h-[2px] rounded-full bg-primary"
                transition={{ type: "spring", stiffness: 550, damping: 42 }}
              />
            )}
          </button>
        ))}
      </div>

      <SwipeTrack swipe={swipe}>
        <MemoryFilesTab
          assistantId={assistant.id}
          enableMemory={enableMemory}
          onOpenSettings={() => setTab("settings")}
        />

        <div className="space-y-6">
          <SettingGroup>
            <SwitchRow
              label={t("assistant_page.memory")}
              description={t("assistant_page.memory_desc")}
              checked={enableMemory}
              onCheckedChange={(checked) => update({ enableMemory: checked })}
            />
            <SwitchRow
              label={t("assistant_page.global_memory")}
              description={t("assistant_page.global_memory_desc")}
              checked={Boolean(assistant.useGlobalMemory)}
              onCheckedChange={(checked) => update({ useGlobalMemory: checked })}
            />
            <SwitchRow
              label={t("assistant_page.memory_auto_dream")}
              description={t("assistant_page.memory_auto_dream_desc")}
              checked={assistant.autoConsolidateMemory !== false}
              onCheckedChange={(checked) => update({ autoConsolidateMemory: checked })}
            />
            <SwitchRow
              label={t("assistant_page.recent_chats")}
              description={t("assistant_page.recent_chats_desc")}
              checked={Boolean(assistant.enableRecentChatsReference)}
              onCheckedChange={(checked) => update({ enableRecentChatsReference: checked })}
            />
          </SettingGroup>

          <SettingGroup>
            <SwitchRow
              label={t("assistant_page.time_reminder")}
              description={t("assistant_page.time_reminder_desc")}
              checked={Boolean(assistant.enableTimeReminder)}
              onCheckedChange={(checked) => update({ enableTimeReminder: checked })}
            />
            {Boolean(assistant.enableTimeReminder) && (
              <NumberFieldRow
                label={t("assistant_page.time_reminder_interval")}
                description={t("assistant_page.time_reminder_interval_desc")}
                min={1}
                value={assistant.timeReminderIntervalMinutes as number | undefined}
                onSave={(value) => update({ timeReminderIntervalMinutes: value ?? 60 })}
              />
            )}
          </SettingGroup>
        </div>
      </SwipeTrack>
    </>
  );
}

// 对应 core 的 groupByDirectory：固定文件置顶，其余按目录约定顺序 + 字母序
const PINNED_PATHS = ["/profile.md", "/preferences.md"];
const DIRECTORY_ORDER = ["/", "/topics", "/areas", "/people"];

function orderOf<T>(list: T[], item: T): number {
  const index = list.indexOf(item);
  return index < 0 ? list.length : index;
}

function groupByDirectory(files: MemoryFileSummaryDto[]): [string, MemoryFileSummaryDto[]][] {
  const sorted = [...files].sort(
    (a, b) =>
      orderOf(PINNED_PATHS, a.path) - orderOf(PINNED_PATHS, b.path) || a.path.localeCompare(b.path),
  );
  const groups = new Map<string, MemoryFileSummaryDto[]>();
  for (const file of sorted) {
    const list = groups.get(file.directory) ?? [];
    list.push(file);
    groups.set(file.directory, list);
  }
  return [...groups.entries()].sort(
    (a, b) =>
      orderOf(DIRECTORY_ORDER, a[0]) - orderOf(DIRECTORY_ORDER, b[0]) || a[0].localeCompare(b[0]),
  );
}

interface EditorState {
  isNew: boolean;
  path: string;
  title: string;
  description: string;
  aliases: string;
  body: string;
  version?: string;
}

function MemoryFilesTab({
  assistantId,
  enableMemory,
  onOpenSettings,
}: {
  assistantId: string;
  enableMemory: boolean;
  onOpenSettings: () => void;
}) {
  const { t } = useTranslation();
  const [files, setFiles] = React.useState<MemoryFileSummaryDto[]>([]);
  const [consolidation, setConsolidation] = React.useState<MemoryConsolidationStatusDto | null>(
    null,
  );
  const [loaded, setLoaded] = React.useState(false);
  const [editor, setEditor] = React.useState<EditorState | null>(null);
  const [saving, setSaving] = React.useState(false);
  const [pendingDelete, setPendingDelete] = React.useState<MemoryFileSummaryDto | null>(null);
  const [organizing, setOrganizing] = React.useState(false);

  const refresh = React.useCallback(async () => {
    try {
      const response = await api.get<MemoryFilesResponseDto>(
        `memory/files?assistantId=${encodeURIComponent(assistantId)}`,
      );
      setFiles(response.files);
      setConsolidation(response.consolidation);
    } catch (error) {
      toast.error(patchErrorMessage(error, t("assistant_page.memory_load_failed")));
    } finally {
      setLoaded(true);
    }
  }, [assistantId, t]);

  React.useEffect(() => {
    void refresh();
  }, [refresh]);

  // 整理期间轮询状态（organize 是异步的）
  React.useEffect(() => {
    if (!consolidation?.running && !organizing) return;
    const id = window.setInterval(async () => {
      try {
        const status = await api.get<MemoryConsolidationStatusDto>(
          `memory/consolidation?assistantId=${encodeURIComponent(assistantId)}`,
        );
        setConsolidation(status);
        if (!status.running) {
          setOrganizing(false);
          void refresh();
        }
      } catch {
        // 轮询失败忽略，下一轮再试
      }
    }, 3000);
    return () => window.clearInterval(id);
  }, [consolidation?.running, organizing, assistantId, refresh]);

  const onOrganize = async () => {
    try {
      await api.post(`memory/organize?assistantId=${encodeURIComponent(assistantId)}`);
      setOrganizing(true);
      setConsolidation((prev) => (prev ? { ...prev, running: true } : prev));
    } catch (error) {
      toast.error(patchErrorMessage(error, t("assistant_page.memory_save_failed")));
    }
  };

  const openFile = async (path: string) => {
    try {
      const detail = await api.get<MemoryFileDetailDto>(
        `memory/file?assistantId=${encodeURIComponent(assistantId)}&path=${encodeURIComponent(path)}`,
      );
      setEditor({
        isNew: false,
        path: detail.path,
        title: detail.title,
        description: detail.description,
        aliases: detail.aliases.join(", "),
        body: detail.body,
        version: detail.version,
      });
    } catch (error) {
      toast.error(patchErrorMessage(error, t("assistant_page.memory_load_failed")));
    }
  };

  const onSave = async () => {
    if (!editor) return;
    setSaving(true);
    try {
      await api.post("memory/file", {
        assistantId,
        path: editor.path,
        title: editor.title,
        description: editor.description,
        aliases: editor.aliases
          .split(/[,，]/)
          .map((x) => x.trim())
          .filter(Boolean),
        body: editor.body,
        version: editor.version,
      });
      toast.success(t("assistant_page.memory_saved"));
      setEditor(null);
      void refresh();
    } catch (error) {
      toast.error(patchErrorMessage(error, t("assistant_page.memory_save_failed")));
      // 版本冲突时拉最新列表，避免继续基于过期数据编辑
      void refresh();
    } finally {
      setSaving(false);
    }
  };

  const onDelete = async (file: MemoryFileSummaryDto) => {
    try {
      await api.delete(
        `memory/file?assistantId=${encodeURIComponent(assistantId)}&path=${encodeURIComponent(file.path)}`,
      );
      toast.success(t("assistant_page.memory_deleted"));
      setPendingDelete(null);
      void refresh();
    } catch (error) {
      toast.error(patchErrorMessage(error, t("assistant_page.memory_save_failed")));
    }
  };

  if (!loaded) {
    return (
      <div className="flex justify-center py-8 text-muted-foreground">
        <Loader2 className="size-5 animate-spin" />
      </div>
    );
  }

  const groups = groupByDirectory(files);
  const showConsolidation = enableMemory && consolidation;

  return (
    <>
      <div className="flex justify-end">
        <Button
          size="sm"
          variant="secondary"
          onClick={() =>
            setEditor({ isNew: true, path: "", title: "", description: "", aliases: "", body: "" })
          }
        >
          <Plus className="size-4" />
          {t("assistant_page.memory_new")}
        </Button>
      </div>

      {showConsolidation && (
        <div className="flex items-center gap-3 px-4 py-3 text-sm">
          <Brain className="size-4 shrink-0 text-muted-foreground" />
          <span className="flex-1 text-muted-foreground">
            {consolidation.running || organizing ? (
              <span className="inline-flex items-center gap-1.5">
                <Loader2 className="size-3.5 animate-spin" />
                {t("assistant_page.memory_organize_running")}
              </span>
            ) : consolidation.pendingTurns > 0 ? (
              t("assistant_page.memory_pending_turns", { count: consolidation.pendingTurns })
            ) : consolidation.lastRun ? (
              t("assistant_page.memory_last_run", {
                time: new Date(consolidation.lastRun.finishedAt).toLocaleString(),
              })
            ) : (
              t("assistant_page.memory_no_run")
            )}
          </span>
          {consolidation.lastRun?.error && !consolidation.running && (
            <span
              className="max-w-[10rem] truncate text-xs text-red-500"
              title={consolidation.lastRun.error}
            >
              {consolidation.lastRun.error}
            </span>
          )}
          <Button
            size="sm"
            variant="outline"
            disabled={consolidation.running || organizing}
            onClick={() => void onOrganize()}
          >
            <Sparkles className="size-3.5" />
            {t("assistant_page.memory_organize")}
          </Button>
        </div>
      )}

      {groups.length === 0 ? (
        <div className="flex flex-col items-center gap-3 py-12 text-center">
          <BookOpenText className="size-8 text-muted-foreground" />
          <div className="text-sm text-muted-foreground">{t("assistant_page.memory_empty")}</div>
          {!enableMemory && (
            <Button size="sm" variant="secondary" onClick={onOpenSettings}>
              {t("assistant_page.memory_go_settings")}
            </Button>
          )}
        </div>
      ) : (
        groups.map(([directory, groupFiles]) => (
          <SettingGroup
            key={directory}
            title={directory === "/" ? t("assistant_page.memory_dir_root") : directory}
          >
            {groupFiles.map((file) => (
              <div key={file.path} className="flex items-center gap-2 px-4 py-3">
                <button
                  type="button"
                  className="min-w-0 flex-1 text-left"
                  onClick={() => void openFile(file.path)}
                >
                  <div className="truncate text-sm">{file.title}</div>
                  <div className="mt-0.5 flex items-center gap-2 text-xs text-muted-foreground">
                    {file.description && <span className="truncate">{file.description}</span>}
                    <span className="shrink-0">{new Date(file.updatedAt).toLocaleString()}</span>
                  </div>
                </button>
                <Button variant="ghost" size="icon-sm" onClick={() => void openFile(file.path)}>
                  <Pencil className="size-4" />
                </Button>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  className="text-destructive hover:text-destructive"
                  onClick={() => setPendingDelete(file)}
                >
                  <Trash2 className="size-4" />
                </Button>
              </div>
            ))}
          </SettingGroup>
        ))
      )}

      {/* 文件编辑对话框 */}
      <Dialog open={editor !== null} onOpenChange={(open) => !open && setEditor(null)}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>
              {editor?.isNew ? t("assistant_page.memory_new") : t("assistant_page.memory_edit")}
            </DialogTitle>
            <DialogDescription>
              {editor && !editor.isNew && <span className="font-mono text-xs">{editor.path}</span>}
            </DialogDescription>
          </DialogHeader>
          {editor && (
            <div className="space-y-3">
              {editor.isNew && (
                <div className="space-y-1.5">
                  <label className="text-sm font-medium">{t("assistant_page.memory_path")}</label>
                  <Input
                    value={editor.path}
                    onChange={(e) => setEditor({ ...editor, path: e.target.value })}
                    placeholder="/topics/example.md"
                  />
                </div>
              )}
              <div className="grid grid-cols-2 gap-3">
                <div className="space-y-1.5">
                  <label className="text-sm font-medium">
                    {t("assistant_page.memory_field_title")}
                  </label>
                  <Input
                    value={editor.title}
                    onChange={(e) => setEditor({ ...editor, title: e.target.value })}
                  />
                </div>
                <div className="space-y-1.5">
                  <label className="text-sm font-medium">
                    {t("assistant_page.memory_field_aliases")}
                  </label>
                  <Input
                    value={editor.aliases}
                    onChange={(e) => setEditor({ ...editor, aliases: e.target.value })}
                    placeholder="a, b, c"
                  />
                </div>
              </div>
              <div className="space-y-1.5">
                <label className="text-sm font-medium">
                  {t("assistant_page.memory_field_description")}
                </label>
                <Input
                  value={editor.description}
                  onChange={(e) => setEditor({ ...editor, description: e.target.value })}
                />
              </div>
              <div className="space-y-1.5">
                <label className="text-sm font-medium">
                  {t("assistant_page.memory_field_body")}
                </label>
                <Textarea
                  value={editor.body}
                  onChange={(e) => setEditor({ ...editor, body: e.target.value })}
                  rows={12}
                  className="font-mono text-xs"
                />
              </div>
            </div>
          )}
          <DialogFooter>
            <Button variant="secondary" onClick={() => setEditor(null)}>
              {t("settings_page.cancel")}
            </Button>
            <Button
              disabled={saving || (editor?.isNew === true && !editor.path.endsWith(".md"))}
              onClick={() => void onSave()}
            >
              {saving && <Loader2 className="size-4 animate-spin" />}
              {t("settings_page.save")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* 删除确认 */}
      <Dialog
        open={pendingDelete !== null}
        onOpenChange={(open) => !open && setPendingDelete(null)}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{t("assistant_page.memory_delete_title")}</DialogTitle>
            <DialogDescription className="break-all font-mono text-xs">
              {pendingDelete?.path}
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="secondary" onClick={() => setPendingDelete(null)}>
              {t("settings_page.cancel")}
            </Button>
            <Button
              variant="destructive"
              onClick={() => pendingDelete && void onDelete(pendingDelete)}
            >
              {t("assistant_page.delete")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
