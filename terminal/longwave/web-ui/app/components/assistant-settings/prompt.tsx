import * as React from "react";

import { ChevronDown, Plus, RotateCcw, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";

import { SettingGroup } from "~/components/assistant-settings/shell";
import { SettingsSelect } from "~/components/settings/controls";
import { SwitchRow, type AssistantEditorApi } from "~/lib/assistant-editor";
import { Button } from "~/components/ui/button";
import { Checkbox } from "~/components/ui/checkbox";
import type { AssistantProfile, AssistantRegex } from "~/types";

const newId = () => crypto.randomUUID();

// DefaultPlaceholderProvider.placeholders 的前端映射（点击插入 {{key}}）
const TEMPLATE_PLACEHOLDERS = [
  "cur_date",
  "model_id",
  "model_name",
  "locale",
  "timezone",
  "system_version",
  "device_info",
  "nickname",
  "char",
  "user",
];

interface PresetMessage {
  id: string;
  role: string;
  parts: Record<string, unknown>[];
  [key: string]: unknown;
}

function presetText(message: PresetMessage): string {
  return message.parts
    .filter((part) => part.type === "text")
    .map((part) => String(part.text ?? ""))
    .join("\n");
}

function presetSetText(message: PresetMessage, text: string): PresetMessage {
  const hasText = message.parts.some((part) => part.type === "text");
  let replaced = false;
  const parts = hasText
    ? message.parts.map((part) => {
        if (part.type === "text" && !replaced) {
          replaced = true;
          return { ...part, text };
        }
        return part;
      })
    : [...message.parts, { type: "text", text }];
  return { ...message, parts };
}

const AFFECTING_SCOPES = ["USER", "ASSISTANT"] as const;

function RegexField({
  label,
  value,
  placeholder,
  mono,
  onSave,
}: {
  label: string;
  value: string;
  placeholder?: string;
  mono?: boolean;
  onSave: (value: string) => void;
}) {
  return (
    <label className="block">
      <span className="mb-1 block text-xs text-muted-foreground">{label}</span>
      <input
        className={
          "h-8 w-full rounded-none border-b border-[color:var(--lw-input-line)] bg-transparent px-2.5 text-sm outline-none hover:border-input focus-visible:border-primary " +
          (mono ? "font-mono text-xs" : "")
        }
        defaultValue={value}
        key={value}
        placeholder={placeholder}
        onBlur={(event) => {
          if (event.target.value !== value) onSave(event.target.value);
        }}
      />
    </label>
  );
}

export function AssistantPromptSection({ editor }: { editor: AssistantEditorApi }) {
  const { t } = useTranslation();
  const assistant = editor.assistant;
  const promptRef = React.useRef<HTMLTextAreaElement>(null);
  const [expandedRegexes, setExpandedRegexes] = React.useState<Set<string>>(new Set());

  if (!assistant) return null;
  const update = (fields: Partial<AssistantProfile>) => editor.patchAndSave(fields);

  const systemPrompt = (assistant.systemPrompt as string | undefined) ?? "";
  const messageTemplate = (assistant.messageTemplate as string | undefined) ?? "{{ message }}";
  const presetMessages = (assistant.presetMessages as PresetMessage[] | undefined) ?? [];
  const regexes = (assistant.regexes as AssistantRegex[] | undefined) ?? [];

  const insertPlaceholder = (key: string) => {
    const token = `{{${key}}}`;
    const textarea = promptRef.current;
    if (textarea) {
      const start = textarea.selectionStart;
      const end = textarea.selectionEnd;
      editor.patch({
        systemPrompt: textarea.value.slice(0, start) + token + textarea.value.slice(end),
      });
      requestAnimationFrame(() => {
        textarea.focus();
        textarea.setSelectionRange(start + token.length, start + token.length);
      });
    } else {
      editor.patch({ systemPrompt: systemPrompt + token });
    }
  };

  const updatePreset = (index: number, patch: Partial<PresetMessage>, save: boolean) => {
    const next = presetMessages.map((message, i) =>
      i === index ? { ...message, ...patch } : message,
    );
    if (save) editor.patchAndSave({ presetMessages: next } as Partial<AssistantProfile>);
    else editor.patch({ presetMessages: next } as Partial<AssistantProfile>);
  };

  const updateRegex = (index: number, patch: Partial<AssistantRegex>) => {
    update({ regexes: regexes.map((regex, i) => (i === index ? { ...regex, ...patch } : regex)) });
  };

  return (
    <>
      <SettingGroup title={t("assistant_page.system_prompt")}>
        <div className="px-4 py-3">
          <textarea
            ref={promptRef}
            className="w-full rounded-none border-b border-[color:var(--lw-input-line)] bg-transparent px-3 py-2 text-sm outline-none hover:border-input focus-visible:border-primary"
            rows={8}
            value={systemPrompt}
            placeholder={t("assistant_page.system_prompt_placeholder")}
            onChange={(event) => editor.patch({ systemPrompt: event.target.value })}
            onBlur={editor.commit}
          />
          <div className="mt-2 text-xs text-muted-foreground">
            {t("assistant_page.available_variables")}
          </div>
          <div className="mt-1 flex flex-wrap gap-1.5">
            {TEMPLATE_PLACEHOLDERS.map((key) => (
              <button
                key={key}
                type="button"
                className="rounded-md border border-border bg-muted px-2 py-0.5 font-mono text-xs hover:bg-accent"
                onClick={() => insertPlaceholder(key)}
              >
                {`{{${key}}}`}
              </button>
            ))}
          </div>
        </div>
        <SwitchRow
          label={t("assistant_page.allow_conversation_system_prompt")}
          description={t("assistant_page.allow_conversation_system_prompt_desc")}
          checked={Boolean(assistant.allowConversationSystemPrompt)}
          onCheckedChange={(checked) => update({ allowConversationSystemPrompt: checked })}
        />
      </SettingGroup>

      <SettingGroup title={t("assistant_page.message_template")}>
        <div className="flex items-center justify-between px-4 pt-3">
          <span className="text-sm text-muted-foreground">
            {t("assistant_page.message_template_desc")}
          </span>
          <Button
            variant="ghost"
            size="icon"
            aria-label={t("assistant_page.reset")}
            onClick={() => update({ messageTemplate: "{{ message }}" })}
          >
            <RotateCcw className="size-4" />
          </Button>
        </div>
        <div className="px-4 pb-3 pt-2">
          <textarea
            className="w-full rounded-none border-b border-[color:var(--lw-input-line)] bg-transparent px-3 py-2 font-mono text-xs outline-none hover:border-input focus-visible:border-primary"
            rows={5}
            value={messageTemplate}
            onChange={(event) => editor.patch({ messageTemplate: event.target.value })}
            onBlur={editor.commit}
          />
          {!messageTemplate.includes("{{ message }}") && (
            <div className="mt-1 text-xs text-destructive">
              {t("assistant_page.message_template_missing_message")}
            </div>
          )}
        </div>
      </SettingGroup>

      <SettingGroup title={t("assistant_page.preset_messages")}>
        {presetMessages.length === 0 && (
          <div className="px-4 py-3 text-sm text-muted-foreground">
            {t("assistant_page.preset_messages_empty")}
          </div>
        )}
        {presetMessages.map((message, index) => (
          <div key={message.id ?? index} className="space-y-2 px-4 py-3">
            <div className="flex items-center gap-2">
              <SettingsSelect
                value={message.role}
                options={[
                  { value: "user", label: t("assistant_page.role_user") },
                  { value: "assistant", label: t("assistant_page.role_assistant") },
                ]}
                onChange={(role) => updatePreset(index, { role }, true)}
              />
              <div className="flex-1" />
              <Button
                variant="ghost"
                size="icon"
                className="text-destructive"
                aria-label={t("assistant_page.delete")}
                onClick={() =>
                  update({
                    presetMessages: presetMessages.filter((_, i) => i !== index),
                  } as Partial<AssistantProfile>)
                }
              >
                <Trash2 className="size-4" />
              </Button>
            </div>
            <textarea
              className="w-full rounded-none border-b border-[color:var(--lw-input-line)] bg-transparent px-3 py-2 text-sm outline-none hover:border-input focus-visible:border-primary"
              rows={3}
              value={presetText(message)}
              onChange={(event) =>
                updatePreset(index, presetSetText(message, event.target.value), false)
              }
              onBlur={editor.commit}
            />
          </div>
        ))}
        <div className="px-4 py-3">
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              const lastRole = presetMessages[presetMessages.length - 1]?.role ?? "assistant";
              const role = lastRole === "user" ? "assistant" : "user";
              update({
                presetMessages: [
                  ...presetMessages,
                  { id: newId(), role, parts: [{ type: "text", text: "" }] },
                ],
              } as Partial<AssistantProfile>);
            }}
          >
            <Plus className="size-4" />
            {t("assistant_page.add")}
          </Button>
        </div>
      </SettingGroup>

      <SettingGroup title={t("assistant_page.regexes")}>
        {regexes.length === 0 && (
          <div className="px-4 py-3 text-sm text-muted-foreground">
            {t("assistant_page.regexes_empty")}
          </div>
        )}
        {regexes.map((regex, index) => {
          const expanded = expandedRegexes.has(regex.id);
          return (
            <div key={regex.id} className="px-4 py-2">
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  className="flex min-w-0 flex-1 items-center gap-2 text-left"
                  onClick={() =>
                    setExpandedRegexes((current) => {
                      const next = new Set(current);
                      if (next.has(regex.id)) next.delete(regex.id);
                      else next.add(regex.id);
                      return next;
                    })
                  }
                >
                  <ChevronDown
                    className={
                      "size-4 shrink-0 text-muted-foreground transition-transform " +
                      (expanded ? "" : "-rotate-90")
                    }
                  />
                  <span className="truncate text-sm">
                    {regex.name || t("assistant_page.unnamed_regex")}
                  </span>
                </button>
                <Checkbox
                  checked={regex.enabled !== false}
                  onCheckedChange={(checked) => updateRegex(index, { enabled: checked === true })}
                />
                <Button
                  variant="ghost"
                  size="icon"
                  className="text-destructive"
                  aria-label={t("assistant_page.delete")}
                  onClick={() => update({ regexes: regexes.filter((_, i) => i !== index) })}
                >
                  <Trash2 className="size-4" />
                </Button>
              </div>
              {expanded && (
                <div className="mt-2 space-y-2 rounded-lg bg-muted/40 p-3">
                  <RegexField
                    label={t("assistant_page.regex_name")}
                    value={regex.name ?? ""}
                    onSave={(value) => updateRegex(index, { name: value })}
                  />
                  <RegexField
                    label={t("assistant_page.regex_find")}
                    placeholder="\\b\\w+@\\w+\\.\\w+\\b"
                    mono
                    value={regex.findRegex ?? ""}
                    onSave={(value) => updateRegex(index, { findRegex: value.trim() })}
                  />
                  <RegexField
                    label={t("assistant_page.regex_replace")}
                    placeholder="[EMAIL]"
                    mono
                    value={regex.replaceString ?? ""}
                    onSave={(value) => updateRegex(index, { replaceString: value })}
                  />
                  <div className="flex flex-wrap items-center gap-3">
                    <span className="text-xs text-muted-foreground">
                      {t("assistant_page.regex_affecting_scopes")}
                    </span>
                    {AFFECTING_SCOPES.map((scope) => {
                      const scopes = (regex.affectingScope as string[] | undefined) ?? [];
                      const selected = scopes.includes(scope);
                      return (
                        <button
                          key={scope}
                          type="button"
                          className={
                            "rounded-full border px-2.5 py-0.5 text-xs " +
                            (selected
                              ? "border-primary bg-primary text-primary-foreground"
                              : "border-border text-muted-foreground")
                          }
                          onClick={() =>
                            updateRegex(index, {
                              affectingScope: selected
                                ? scopes.filter((s) => s !== scope)
                                : [...scopes, scope],
                            })
                          }
                        >
                          {scope}
                        </button>
                      );
                    })}
                  </div>
                  <SwitchRow
                    label={t("assistant_page.regex_visual_only")}
                    checked={Boolean(regex.visualOnly)}
                    onCheckedChange={(checked) => updateRegex(index, { visualOnly: checked })}
                  />
                </div>
              )}
            </div>
          );
        })}
        <div className="px-4 py-3">
          <Button
            variant="outline"
            size="sm"
            onClick={() =>
              update({ regexes: [...regexes, { id: newId(), name: "", enabled: true }] })
            }
          >
            <Plus className="size-4" />
            {t("assistant_page.add")}
          </Button>
        </div>
      </SettingGroup>
    </>
  );
}
