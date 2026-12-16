import * as React from "react";

import { useTranslation } from "react-i18next";

import { ComingSoon, SettingGroup } from "~/components/assistant-settings/shell";
import { SwipeTrack, useSwipeTabs } from "~/components/settings/swipe-track";
import { Checkbox } from "~/components/ui/checkbox";
import type { AssistantEditorApi } from "~/lib/assistant-editor";
import { useSettingsStore } from "~/stores";
import type { AssistantProfile } from "~/types";
import { motion } from "motion/react";

type ExtensionTabId = "quick_messages" | "mode_injections" | "lorebooks" | "skills";

const TABS: ExtensionTabId[] = ["quick_messages", "mode_injections", "lorebooks", "skills"];

interface NamedEntry {
  id: string;
  name?: string;
  title?: string;
  description?: string;
  content?: string;
  [key: string]: unknown;
}

function ToggleList({
  entries,
  selectedIds,
  onToggle,
  emptyText,
  getId,
  getLabel,
  getSupport,
}: {
  entries: NamedEntry[];
  selectedIds: string[];
  onToggle: (id: string, checked: boolean) => void;
  emptyText: string;
  getId?: (entry: NamedEntry) => string;
  getLabel?: (entry: NamedEntry) => string;
  getSupport?: (entry: NamedEntry) => string | undefined;
}) {
  if (entries.length === 0) {
    return <div className="px-4 py-3 text-sm text-muted-foreground">{emptyText}</div>;
  }
  return (
    <>
      {entries.map((entry) => {
        const id = getId ? getId(entry) : entry.id;
        const checked = selectedIds.includes(id);
        const support = getSupport ? getSupport(entry) : undefined;
        return (
          <label
            key={id}
            className="flex cursor-pointer items-center gap-3 rounded-card px-4 py-3 transition-colors hover:bg-accent/50"
          >
            <Checkbox checked={checked} onCheckedChange={(value) => onToggle(id, value === true)} />
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm">
                {getLabel ? getLabel(entry) : entry.name || id}
              </div>
              {support && (
                <div className="mt-0.5 truncate text-xs text-muted-foreground">{support}</div>
              )}
            </div>
          </label>
        );
      })}
    </>
  );
}

export function AssistantExtensionsSection({ editor }: { editor: AssistantEditorApi }) {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const assistant = editor.assistant;
  const [tab, setTab] = React.useState<ExtensionTabId>("quick_messages");
  const swipe = useSwipeTabs({
    count: TABS.length,
    active: TABS.indexOf(tab),
    onSwipe: (next) => setTab(TABS[next]),
  });

  if (!assistant) return null;
  const update = (fields: Partial<AssistantProfile>) => editor.patchAndSave(fields);

  const toggleIn = (
    key: "quickMessageIds" | "modeInjectionIds" | "lorebookIds",
    id: string,
    checked: boolean,
  ) => {
    const current = (assistant[key] as string[] | undefined) ?? [];
    update({
      [key]: checked ? [...current, id] : current.filter((x) => x !== id),
    } as Partial<AssistantProfile>);
  };

  return (
    <>
      <div className="flex gap-8 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {TABS.map((tabId) => (
          <button
            key={tabId}
            type="button"
            className={
              "relative shrink-0 whitespace-nowrap px-3 py-2 text-sm transition-colors " +
              (tab === tabId ? "text-foreground" : "text-muted-foreground hover:text-foreground")
            }
            onClick={() => setTab(tabId)}
          >
            {t(`assistant_page.ext_${tabId}`)}
            {tab === tabId && (
              <motion.span
                layoutId="tab-underline-extensions"
                className="absolute inset-x-1 bottom-0 h-[2px] rounded-full bg-primary"
                transition={{ type: "spring", stiffness: 550, damping: 42 }}
              />
            )}
          </button>
        ))}
      </div>

      <SwipeTrack swipe={swipe}>
        {TABS.map((tabId) => {
          if (tabId === "quick_messages") {
            return (
              <SettingGroup>
                <ToggleList
                  entries={(settings?.quickMessages as NamedEntry[] | undefined) ?? []}
                  selectedIds={(assistant.quickMessageIds as string[] | undefined) ?? []}
                  onToggle={(id, checked) => toggleIn("quickMessageIds", id, checked)}
                  emptyText={t("assistant_page.ext_empty_quick_messages")}
                  getLabel={(entry) => entry.title || entry.id}
                  getSupport={(entry) => entry.content}
                />
              </SettingGroup>
            );
          }
          if (tabId === "mode_injections") {
            return (
              <SettingGroup>
                <ToggleList
                  entries={(settings?.modeInjections as NamedEntry[] | undefined) ?? []}
                  selectedIds={(assistant.modeInjectionIds as string[] | undefined) ?? []}
                  onToggle={(id, checked) => toggleIn("modeInjectionIds", id, checked)}
                  emptyText={t("assistant_page.ext_empty_mode_injections")}
                />
              </SettingGroup>
            );
          }
          if (tabId === "lorebooks") {
            return (
              <SettingGroup>
                <ToggleList
                  entries={(settings?.lorebooks as NamedEntry[] | undefined) ?? []}
                  selectedIds={(assistant.lorebookIds as string[] | undefined) ?? []}
                  onToggle={(id, checked) => toggleIn("lorebookIds", id, checked)}
                  emptyText={t("assistant_page.ext_empty_lorebooks")}
                  getSupport={(entry) => entry.description}
                />
              </SettingGroup>
            );
          }
          return <ComingSoon message={t("assistant_page.ext_skills_placeholder")} />;
        })}
      </SwipeTrack>
    </>
  );
}
