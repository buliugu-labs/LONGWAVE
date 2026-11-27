import * as React from "react";

import { useTranslation } from "react-i18next";

import { SettingGroup } from "~/components/assistant-settings/shell";
import { UIAvatar } from "~/components/ui/ui-avatar";
import {
  NumberFieldRow,
  SwitchRow,
  TextFieldRow,
  avatarToEmojiInput,
  emojiInputToAvatar,
  type AssistantEditorApi,
} from "~/lib/assistant-editor";
import { useSettingsStore } from "~/stores";
import type { AssistantProfile } from "~/types";

const REASONING_LEVELS = ["off", "auto", "low", "medium", "high", "xhigh", "max"] as const;

function SelectRow({
  label,
  description,
  value,
  options,
  onChange,
}: {
  label: string;
  description?: string;
  value: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3">
      <div className="min-w-0">
        <div className="text-sm">{label}</div>
        {description && <div className="mt-0.5 text-xs text-muted-foreground">{description}</div>}
      </div>
      <select
        className="h-9 rounded-lg border border-input bg-transparent px-3 text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50"
        value={value}
        onChange={(event) => onChange(event.target.value)}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
    </div>
  );
}

/** temperature/topP 这类"开关 + 可选浮点"的行 */
function OptionalFloatRow({
  label,
  description,
  value,
  max,
  onSave,
}: {
  label: string;
  description?: string;
  value: number | null | undefined;
  max: number;
  onSave: (value: number | null) => void;
}) {
  const enabled = value != null;
  return (
    <div className="px-4 py-3">
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0">
          <div className="text-sm">{label}</div>
          {description && <div className="mt-0.5 text-xs text-muted-foreground">{description}</div>}
        </div>
        <label className="flex items-center gap-2">
          {enabled && (
            <input
              type="number"
              min={0}
              max={max}
              step={0.1}
              className="h-9 w-24 rounded-lg border border-input bg-transparent px-3 text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50"
              defaultValue={String(value)}
              key={String(value)}
              onBlur={(event) => {
                const num = Number(event.target.value);
                if (!Number.isNaN(num) && num >= 0 && num <= max) {
                  onSave(num);
                }
              }}
            />
          )}
          <input
            type="checkbox"
            className="size-4 accent-primary"
            checked={enabled}
            onChange={(event) => onSave(event.target.checked ? 1 : null)}
          />
        </label>
      </div>
      <div className="mt-1 text-right text-xs text-muted-foreground">0 - {max}</div>
    </div>
  );
}

export function AssistantBasicSection({ editor }: { editor: AssistantEditorApi }) {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const assistant = editor.assistant;
  if (!assistant) return null;

  const chatModels = (settings?.providers ?? []).flatMap((provider) =>
    (provider.models ?? [])
      .filter((model) => model.type === "CHAT")
      .map((model) => ({
        value: model.id,
        label: `${model.displayName || model.modelId} (${provider.name})`,
      })),
  );
  chatModels.unshift({ value: "__default__", label: t("assistant_page.use_global_default") });

  const allTags = settings?.assistantTags ?? [];
  const selectedTags = assistant.tags ?? [];

  const update = (fields: Partial<AssistantProfile>) => editor.patchAndSave(fields);

  return (
    <>
      {/* 头像 */}
      <div className="flex flex-col items-center gap-3 py-4">
        <UIAvatar
          name={assistant.name || "A"}
          avatar={assistant.avatar}
          size="lg"
          className="size-24 rounded-3xl"
        />
        <input
          className="h-9 w-40 rounded-lg border border-input bg-transparent px-3 text-center text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50"
          placeholder={t("assistant_page.avatar_emoji_placeholder")}
          defaultValue={avatarToEmojiInput(assistant.avatar)}
          key={avatarToEmojiInput(assistant.avatar)}
          onBlur={(event) => update({ avatar: emojiInputToAvatar(event.target.value) })}
        />
      </div>

      <SettingGroup>
        <TextFieldRow
          label={t("assistant_page.name")}
          value={assistant.name}
          placeholder={t("assistant_page.unnamed_assistant")}
          onDraftChange={(value) => editor.patch({ name: value })}
          onCommit={editor.commit}
        />
        <div className="px-4 py-3">
          <div className="mb-2 text-sm">{t("assistant_page.tags")}</div>
          {allTags.length === 0 ? (
            <div className="text-xs text-muted-foreground">{t("assistant_page.no_tags")}</div>
          ) : (
            <div className="flex flex-wrap gap-2">
              {allTags.map((tag) => {
                const selected = selectedTags.includes(tag.id);
                return (
                  <button
                    key={tag.id}
                    type="button"
                    className={
                      "rounded-full border px-3 py-1 text-xs transition-colors " +
                      (selected
                        ? "border-primary bg-primary text-primary-foreground"
                        : "border-border text-muted-foreground hover:bg-accent")
                    }
                    onClick={() =>
                      update({
                        tags: selected
                          ? selectedTags.filter((id) => id !== tag.id)
                          : [...selectedTags, tag.id],
                      })
                    }
                  >
                    {tag.name}
                  </button>
                );
              })}
            </div>
          )}
        </div>
        <SwitchRow
          label={t("assistant_page.use_assistant_avatar")}
          description={t("assistant_page.use_assistant_avatar_desc")}
          checked={Boolean(assistant.useAssistantAvatar)}
          onCheckedChange={(checked) => update({ useAssistantAvatar: checked })}
        />
      </SettingGroup>

      <SettingGroup>
        <SelectRow
          label={t("assistant_page.chat_model")}
          description={t("assistant_page.chat_model_desc")}
          value={assistant.chatModelId ?? "__default__"}
          options={chatModels}
          onChange={(value) => update({ chatModelId: value === "__default__" ? null : value })}
        />
        <SelectRow
          label={t("assistant_page.thinking_budget")}
          value={String(assistant.reasoningLevel ?? "auto")}
          options={REASONING_LEVELS.map((level) => ({ value: level, label: level }))}
          onChange={(value) => update({ reasoningLevel: value })}
        />
        <SwitchRow
          label={t("assistant_page.stream_output")}
          description={t("assistant_page.stream_output_desc")}
          checked={assistant.streamOutput !== false}
          onCheckedChange={(checked) => update({ streamOutput: checked })}
        />
      </SettingGroup>

      <SettingGroup>
        <OptionalFloatRow
          label={t("assistant_page.temperature")}
          description={t("assistant_page.temperature_desc")}
          value={assistant.temperature}
          max={2}
          onSave={(value) => update({ temperature: value })}
        />
        <OptionalFloatRow
          label={t("assistant_page.top_p")}
          description={t("assistant_page.top_p_desc")}
          value={assistant.topP}
          max={1}
          onSave={(value) => update({ topP: value })}
        />
        <NumberFieldRow
          label={t("assistant_page.context_message_limit")}
          description={t("assistant_page.context_message_limit_desc")}
          min={0}
          value={assistant.contextMessageLimit}
          onSave={(value) => update({ contextMessageLimit: value ?? 0 })}
        />
        <NumberFieldRow
          label={t("assistant_page.max_tokens")}
          description={t("assistant_page.max_tokens_desc")}
          min={1}
          placeholder={t("assistant_page.max_tokens_no_limit")}
          value={assistant.maxTokens}
          onSave={(value) => update({ maxTokens: value })}
        />
      </SettingGroup>
    </>
  );
}
