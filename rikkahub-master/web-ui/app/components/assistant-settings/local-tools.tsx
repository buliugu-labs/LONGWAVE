import * as React from "react";

import {
  CalendarDays,
  ChartLine,
  Clipboard,
  Clock,
  Code,
  MessageCircleQuestion,
  Smartphone,
  Volume2,
} from "lucide-react";

import { useTranslation } from "react-i18next";

import { SettingGroup } from "~/components/assistant-settings/shell";
import { Switch } from "~/components/ui/switch";
import type { AssistantEditorApi } from "~/lib/assistant-editor";
import type { AssistantProfile } from "~/types";

interface ToolDef {
  type: string;
  icon: React.ComponentType<{ className?: string }>;
  /** 桌面端暂不可用的工具照常展示但不可开启 */
  available: boolean;
}

const TOOLS: ToolDef[] = [
  { type: "javascript_engine", icon: Code, available: true },
  { type: "time_info", icon: Clock, available: true },
  { type: "clipboard", icon: Clipboard, available: true },
  { type: "tts", icon: Volume2, available: false },
  { type: "ask_user", icon: MessageCircleQuestion, available: true },
  { type: "screen_time", icon: Smartphone, available: false },
  { type: "calendar", icon: CalendarDays, available: false },
  { type: "chart_display", icon: ChartLine, available: true },
];

export function AssistantLocalToolsSection({ editor }: { editor: AssistantEditorApi }) {
  const { t } = useTranslation();
  const assistant = editor.assistant;
  if (!assistant) return null;

  const current = (assistant.localTools as { type?: string }[] | undefined) ?? [];
  const has = (type: string) => current.some((item) => item?.type === type);

  const toggle = (type: string, checked: boolean) => {
    const next = checked
      ? [...current.filter((item) => item?.type !== type), { type }]
      : current.filter((item) => item?.type !== type);
    editor.patchAndSave({ localTools: next } as Partial<AssistantProfile>);
  };

  return (
    <SettingGroup>
      {TOOLS.map((tool) => {
        const Icon = tool.icon;
        const checked = has(tool.type);
        return (
          <div key={tool.type} className="flex items-center gap-3 px-4 py-3">
            <div
              className={
                "flex size-9 shrink-0 items-center justify-center rounded-lg " +
                (checked ? "bg-primary/15 text-primary" : "bg-muted text-muted-foreground")
              }
            >
              <Icon className="size-4" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="text-sm">{t(`assistant_page.tool_${tool.type}_title`)}</div>
              <div className="mt-0.5 text-xs text-muted-foreground">
                {t(`assistant_page.tool_${tool.type}_desc`)}
                {!tool.available && (
                  <span className="text-amber-600 dark:text-amber-400">
                    {" "}
                    · {t("assistant_page.tool_unavailable")}
                  </span>
                )}
              </div>
            </div>
            <Switch
              checked={checked}
              disabled={!tool.available}
              onCheckedChange={(value) => toggle(tool.type, value)}
            />
          </div>
        );
      })}
    </SettingGroup>
  );
}
