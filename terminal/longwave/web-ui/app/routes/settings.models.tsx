import * as React from "react";

import { RotateCcw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import {
  REASONING_LEVELS,
  SettingsModelSelect,
  SettingsSelectRow,
} from "~/components/settings/controls";
import { SettingsPageShell } from "~/components/settings/menu";
import { SwipeTrack, useSwipeTabs } from "~/components/settings/swipe-track";
import { SwitchRow } from "~/lib/assistant-editor";
import {
  DEFAULT_OCR_PROMPT,
  DEFAULT_SUGGESTION_PROMPT,
  DEFAULT_TITLE_PROMPT,
  DEFAULT_TRANSLATE_PROMPT,
} from "~/lib/default-prompts";
import { patchErrorMessage, patchSettings } from "~/lib/settings-patch";
import { useTerminalModeGuard } from "~/lib/terminal-mode";
import { useSettingsStore } from "~/stores";
import { motion } from "motion/react";

type PromptSlot = {
  key: string;
  defaultPrompt: string;
  placeholderHint: string;
};

const PROMPT_SLOTS: PromptSlot[] = [
  {
    key: "titlePrompt",
    defaultPrompt: DEFAULT_TITLE_PROMPT,
    placeholderHint: "{content} {locale}",
  },
  {
    key: "suggestionPrompt",
    defaultPrompt: DEFAULT_SUGGESTION_PROMPT,
    placeholderHint: "{content} {locale}",
  },
  {
    key: "translatePrompt",
    defaultPrompt: DEFAULT_TRANSLATE_PROMPT,
    placeholderHint: "{source_text} {target_lang}",
  },
  { key: "ocrPrompt", defaultPrompt: DEFAULT_OCR_PROMPT, placeholderHint: "" },
];

export default function SettingsModelsPage() {
  // 终端模式下模型页暂且停用：直达/残留导航重定向回设置宫格
  useTerminalModeGuard();
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const [tab, setTab] = React.useState<"model" | "prompt">("model");
  const swipe = useSwipeTabs({
    count: 2,
    active: tab === "model" ? 0 : 1,
    onSwipe: (next) => setTab(next === 0 ? "model" : "prompt"),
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
    <SettingsPageShell title={t("settings_page.entry_models")}>
      <div className="flex gap-8 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {(["model", "prompt"] as const).map((tabId) => (
          <button
            key={tabId}
            type="button"
            className={
              "relative shrink-0 whitespace-nowrap px-3 py-2 text-sm transition-colors " +
              (tab === tabId ? "text-foreground" : "text-muted-foreground hover:text-foreground")
            }
            onClick={() => setTab(tabId)}
          >
            {t(`settings_page.models_tab_${tabId}`)}
            {tab === tabId && (
              <motion.span
                layoutId="tab-underline-models"
                className="absolute inset-x-1 bottom-0 h-[2px] rounded-full bg-primary"
                transition={{ type: "spring", stiffness: 550, damping: 42 }}
              />
            )}
          </button>
        ))}
      </div>

      <SwipeTrack swipe={swipe}>
        <div className="space-y-4">
          <div className="space-y-1">
            <ModelRow
              label={t("settings_page.default_chat_model")}
              description={t("settings_page.default_chat_model_desc")}
            >
              <SettingsModelSelect
                value={settings.chatModelId}
                type="CHAT"
                onPatch={(modelId) => patch({ chatModelId: modelId })}
              />
            </ModelRow>
            <ModelRow
              label={t("settings_page.fast_model")}
              description={t("settings_page.fast_model_desc")}
            >
              <SettingsModelSelect
                value={settings.fastModelId as string | undefined}
                type="CHAT"
                onPatch={(modelId) => patch({ fastModelId: modelId })}
              />
            </ModelRow>
            <SettingsSelectRow
              label={t("settings_page.fast_model_thinking")}
              value={String(settings.fastModelReasoningLevel ?? "auto")}
              options={REASONING_LEVELS.map((level) => ({ value: level, label: level }))}
              onChange={(value) => void patch({ fastModelReasoningLevel: value })}
            />
            <ModelRow
              label={t("settings_page.memory_model")}
              description={t("settings_page.memory_model_desc")}
            >
              <SettingsModelSelect
                value={(settings.memoryModelId as string | null | undefined) ?? null}
                type="CHAT"
                allowClear
                clearLabel={t("settings_page.follow_default")}
                onPatch={(modelId) => patch({ memoryModelId: modelId })}
              />
            </ModelRow>
            <SettingsSelectRow
              label={t("settings_page.memory_model_thinking")}
              value={String(settings.memoryModelReasoningLevel ?? "auto")}
              options={REASONING_LEVELS.map((level) => ({ value: level, label: level }))}
              onChange={(value) => void patch({ memoryModelReasoningLevel: value })}
            />
            <ModelRow
              label={t("settings_page.image_model")}
              description={t("settings_page.image_model_desc")}
            >
              <SettingsModelSelect
                value={settings.imageGenerationModelId as string | undefined}
                type="IMAGE"
                allowClear
                onPatch={(modelId) => patch({ imageGenerationModelId: modelId })}
              />
            </ModelRow>
            <ModelRow
              label={t("settings_page.translate_model")}
              description={t("settings_page.translate_model_desc")}
            >
              <SettingsModelSelect
                value={settings.translateModeId as string | undefined}
                type="CHAT"
                onPatch={(modelId) => patch({ translateModeId: modelId })}
              />
            </ModelRow>
            <ModelRow
              label={t("settings_page.ocr_model")}
              description={t("settings_page.ocr_model_desc")}
            >
              <SettingsModelSelect
                value={settings.ocrModelId as string | undefined}
                type="CHAT"
                onPatch={(modelId) => patch({ ocrModelId: modelId })}
              />
            </ModelRow>
          </div>

          <div className="space-y-1">
            <SwitchRow
              label={t("settings_page.auto_title")}
              description={t("settings_page.auto_title_desc")}
              checked={settings.enableAutoTitle !== false}
              onCheckedChange={(checked) => void patch({ enableAutoTitle: checked })}
            />
            <SwitchRow
              label={t("settings_page.auto_suggestion")}
              description={t("settings_page.auto_suggestion_desc")}
              checked={settings.enableSuggestion !== false}
              onCheckedChange={(checked) => void patch({ enableSuggestion: checked })}
            />
          </div>
        </div>

        <div className="space-y-4">
          <div className="space-y-4">
            {PROMPT_SLOTS.map((slot) => (
              <PromptCard key={slot.key} slot={slot} settings={settings} patch={patch} />
            ))}
          </div>
          <div>
            <SettingsSelectRow
              label={t("settings_page.translate_thinking_budget")}
              value={String(settings.translateThinkingBudget ?? 0)}
              options={[
                { value: "0", label: t("settings_page.thinking_off") },
                { value: "-1", label: "auto" },
                ...REASONING_LEVELS.filter((l) => !["off", "auto"].includes(l)).map((level) => ({
                  value: String(
                    { low: 1000, medium: 2000, high: 8000, xhigh: 16000, max: 32000 }[
                      level as "low"
                    ] ?? 0,
                  ),
                  label: level,
                })),
              ]}
              onChange={(value) => void patch({ translateThinkingBudget: Number(value) })}
            />
          </div>
        </div>
      </SwipeTrack>
    </SettingsPageShell>
  );
}

function ModelRow({
  label,
  description,
  children,
}: {
  label: string;
  description?: string;
  children: React.ReactNode;
}) {
  return (
    <div>
      <div className="px-4 pt-3">
        <div className="text-sm">{label}</div>
        {description && <div className="mt-0.5 text-xs text-muted-foreground">{description}</div>}
      </div>
      {children}
    </div>
  );
}

function PromptCard({
  slot,
  settings,
  patch,
}: {
  slot: PromptSlot;
  settings: NonNullable<ReturnType<typeof useSettingsStore.getState>["settings"]>;
  patch: (fields: Record<string, unknown>) => Promise<void>;
}) {
  const { t } = useTranslation();
  const key = slot.key as keyof typeof settings;
  const value = (settings[key] as string | undefined) ?? "";
  const isDefault = value.trim() === slot.defaultPrompt.trim();

  return (
    <div>
      <div className="flex items-center justify-between px-4 pt-3">
        <div className="space-y-0.5">
          <div className="text-sm">{t(`settings_page.prompt_${slot.key}`)}</div>
          {slot.placeholderHint && (
            <div className="font-mono text-xs text-muted-foreground">{slot.placeholderHint}</div>
          )}
        </div>
        <div className="flex items-center gap-1">
          {!isDefault && (
            <span className="text-xs text-amber-600 dark:text-amber-400">
              {t("settings_page.prompt_modified")}
            </span>
          )}
          <button
            type="button"
            title={t("settings_page.reset")}
            className="rounded-lg p-1.5 text-muted-foreground hover:bg-accent"
            onClick={() => void patch({ [slot.key]: slot.defaultPrompt })}
          >
            <RotateCcw className="size-4" />
          </button>
        </div>
      </div>
      <div className="px-4 pb-3 pt-2">
        <textarea
          className="w-full rounded-none border-b border-[color:var(--lw-input-line)] bg-transparent px-3 py-2 text-sm outline-none hover:border-input focus-visible:border-primary"
          rows={6}
          defaultValue={value}
          key={`${slot.key}-${isDefault}`}
          onBlur={(event) => {
            if (event.target.value !== value) void patch({ [slot.key]: event.target.value });
          }}
        />
      </div>
    </div>
  );
}
