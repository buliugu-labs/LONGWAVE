import { useNavigate } from "react-router";

import { Pencil, Plus, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { SettingsPageShell } from "~/components/settings/menu";
import { AIIcon } from "~/components/ui/ai-icon";
import { Button } from "~/components/ui/button";
import api from "~/services/api";
import { patchErrorMessage } from "~/lib/settings-patch";
import { confirmDialog } from "~/components/dialog-service";
import { useSettingsStore } from "~/stores";
import type { AssistantProfile } from "~/types";

function newId(): string {
  return crypto.randomUUID();
}

export default function SettingsAssistantsPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const settings = useSettingsStore((state) => state.settings);

  if (!settings) return null;

  const openDetail = (assistantId: string) => navigate(`/settings/assistants/${assistantId}`);

  const handleAdd = async () => {
    const id = newId();
    try {
      await api.post("settings/assistant/save", { id, name: "", tags: [] });
      openDetail(id);
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  const handleDelete = async (assistant: AssistantProfile) => {
    if (settings.assistants.length <= 1) {
      toast.error(t("settings_page.cannot_delete_last_assistant"));
      return;
    }
    if (
      !(await confirmDialog({
        title: t("settings_page.delete_assistant_confirm", { name: assistant.name }),
        destructive: true,
      }))
    ) {
      return;
    }
    try {
      await api.post("settings/assistant/delete", { assistantId: assistant.id });
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  return (
    <SettingsPageShell title={t("settings_page.assistants")}>
      <div className="flex justify-end">
        <Button size="sm" onClick={() => void handleAdd()}>
          <Plus className="size-4" />
          {t("settings_page.add_assistant")}
        </Button>
      </div>
      <div className="space-y-2">
        {settings.assistants.map((assistant) => (
          <div
            key={assistant.id}
            className="flex cursor-pointer items-center gap-3 rounded-card p-3 transition-colors hover:bg-accent/50"
            onClick={() => openDetail(assistant.id)}
          >
            <AIIcon name={assistant.name || "A"} size={32} />
            <div className="min-w-0 flex-1">
              <span className="truncate text-sm font-medium">
                {assistant.name || t("settings_page.unnamed_assistant")}
              </span>
              <div className="mt-0.5 truncate text-xs text-muted-foreground">
                {assistant.systemPrompt
                  ? String(assistant.systemPrompt).slice(0, 80)
                  : t("settings_page.no_system_prompt")}
              </div>
            </div>
            <Button
              variant="ghost"
              size="icon"
              onClick={(event) => {
                event.stopPropagation();
                openDetail(assistant.id);
              }}
              aria-label={t("settings_page.edit")}
            >
              <Pencil className="size-4" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              className="text-destructive"
              onClick={(event) => {
                event.stopPropagation();
                void handleDelete(assistant);
              }}
              aria-label={t("settings_page.delete")}
            >
              <Trash2 className="size-4" />
            </Button>
          </div>
        ))}
      </div>
    </SettingsPageShell>
  );
}
