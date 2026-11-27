import * as React from "react";
import { Link, Navigate, useParams } from "react-router";

import {
  ArrowLeft,
  Brain,
  ChevronRight,
  Loader2,
  MessageSquare,
  Puzzle,
  Settings2,
  Wrench,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import { assistantSectionPath } from "~/components/assistant-settings/shell";
import { Button } from "~/components/ui/button";
import { UIAvatar } from "~/components/ui/ui-avatar";
import { useAssistantEditor } from "~/lib/assistant-editor";
import { useSettingsStore } from "~/stores";

const SECTIONS = [
  { id: "basic", icon: Settings2 },
  { id: "prompt", icon: MessageSquare },
  { id: "extensions", icon: Puzzle },
  { id: "memory", icon: Brain },
  { id: "local_tools", icon: Wrench },
] as const;

export default function AssistantDetailPage() {
  const { t } = useTranslation();
  const { assistantId } = useParams<{ assistantId: string }>();
  const editor = useAssistantEditor(assistantId);
  const settings = useSettingsStore((state) => state.settings);

  if (!assistantId) return <Navigate to="/settings" replace />;
  if (!editor.assistant) {
    if (settings) return <Navigate to="/settings" replace />;
    return (
      <div className="flex min-h-svh items-center justify-center text-muted-foreground">
        <Loader2 className="size-5 animate-spin" />
      </div>
    );
  }

  const assistant = editor.assistant;
  const name = assistant.name || t("assistant_page.unnamed_assistant");
  const tags = assistant.tags ?? [];
  const allTags = settings?.assistantTags ?? [];
  const systemPrompt = String(assistant.systemPrompt ?? "");

  return (
    <div className="mx-auto min-h-svh w-full max-w-3xl px-4 py-6">
      <div className="mb-4 flex items-center gap-2">
        <Button variant="ghost" size="icon" asChild aria-label={t("settings_page.back")}>
          <Link to="/settings/assistants">
            <ArrowLeft className="size-4" />
          </Link>
        </Button>
        <h1 className="text-xl font-semibold">{t("assistant_page.title")}</h1>
      </div>

      <div className="flex flex-col items-center gap-3 py-6">
        <UIAvatar
          name={name}
          avatar={assistant.avatar}
          size="lg"
          className="size-28 rounded-3xl"
        />
        <div className="text-center text-2xl font-semibold">{name}</div>
        {tags.length > 0 && (
          <div className="flex flex-wrap justify-center gap-2">
            {tags.map((tagId) => {
              const tag = allTags.find((x) => x.id === tagId);
              if (!tag) return null;
              return (
                <span key={tagId} className="rounded-full bg-muted px-3 py-1 text-xs">
                  {tag.name}
                </span>
              );
            })}
          </div>
        )}
        {systemPrompt && (
          <p className="line-clamp-2 max-w-md text-center text-sm text-muted-foreground">
            {systemPrompt}
          </p>
        )}
      </div>

      <div className="space-y-3">
        <div className="divide-y divide-border rounded-xl border border-border bg-card">
          {SECTIONS.slice(0, 2).map((section) => (
            <SectionLink key={section.id} assistantId={assistantId} section={section.id} />
          ))}
        </div>
        <div className="divide-y divide-border rounded-xl border border-border bg-card">
          {SECTIONS.slice(2).map((section) => (
            <SectionLink key={section.id} assistantId={assistantId} section={section.id} />
          ))}
        </div>
      </div>
    </div>
  );
}

function SectionLink({
  assistantId,
  section,
}: {
  assistantId: string;
  section: (typeof SECTIONS)[number]["id"];
}) {
  const { t } = useTranslation();
  const Icon = SECTIONS.find((x) => x.id === section)!.icon;
  return (
    <Link
      to={assistantSectionPath(assistantId, section)}
      className="flex items-center gap-3 px-4 py-3.5 hover:bg-accent/50"
    >
      <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/15 text-primary">
        <Icon className="size-4" />
      </div>
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium">{t(`assistant_page.tab_${section}`)}</div>
        <div className="mt-0.5 truncate text-xs text-muted-foreground">
          {t(`assistant_page.tab_${section}_desc`)}
        </div>
      </div>
      <ChevronRight className="size-4 shrink-0 text-muted-foreground" />
    </Link>
  );
}
