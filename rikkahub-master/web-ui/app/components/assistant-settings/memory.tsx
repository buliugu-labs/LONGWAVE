import * as React from "react";

import { useTranslation } from "react-i18next";

import { ComingSoon, SettingGroup } from "~/components/assistant-settings/shell";
import { NumberFieldRow, SwitchRow, type AssistantEditorApi } from "~/lib/assistant-editor";
import type { AssistantProfile } from "~/types";

type MemoryTabId = "files" | "settings";

export function AssistantMemorySection({ editor }: { editor: AssistantEditorApi }) {
  const { t } = useTranslation();
  const assistant = editor.assistant;
  const [tab, setTab] = React.useState<MemoryTabId>("files");

  if (!assistant) return null;
  const update = (fields: Partial<AssistantProfile>) => editor.patchAndSave(fields);
  const enableMemory = Boolean(assistant.enableMemory);

  return (
    <>
      <div className="flex gap-1 rounded-xl border border-border bg-card p-1">
        {(["files", "settings"] as MemoryTabId[]).map((tabId) => (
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
            {t(`assistant_page.memory_tab_${tabId}`)}
          </button>
        ))}
      </div>

      {tab === "files" && (
        <div className="space-y-4">
          <ComingSoon message={t("assistant_page.memory_files_placeholder")} />
          {!enableMemory && (
            <div className="text-center text-sm text-muted-foreground">
              {t("assistant_page.memory_files_placeholder_disabled")}
            </div>
          )}
        </div>
      )}

      {tab === "settings" && (
        <>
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
        </>
      )}
    </>
  );
}
