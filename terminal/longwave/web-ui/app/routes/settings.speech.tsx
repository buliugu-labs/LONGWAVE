import * as React from "react";

import { Plus, Trash2, Volume2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { SettingsPageShell } from "~/components/settings/menu";
import { SwipeTrack, useSwipeTabs } from "~/components/settings/swipe-track";
import { SwitchRow } from "~/lib/assistant-editor";
import { patchErrorMessage, patchSettings } from "~/lib/settings-patch";
import { useSettingsStore } from "~/stores";
import type { AsrProviderProfile, TtsProviderProfile } from "~/types";
import { Button } from "~/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";
import { Input } from "~/components/ui/input";
import { motion } from "motion/react";

function newId(): string {
  return crypto.randomUUID();
}

type FieldType = "text" | "password" | "number" | "select" | "switch" | "textarea";

interface SpeechField {
  key: string;
  type: FieldType;
  options?: string[];
}

interface SpeechTypeDef {
  serialName: string;
  label: string;
  fields: SpeechField[];
}

const APIKEY: SpeechField = { key: "apiKey", type: "password" };
const BASEURL: SpeechField = { key: "baseUrl", type: "text" };

const TTS_TYPES: SpeechTypeDef[] = [
  {
    serialName: "openai",
    label: "OpenAI TTS",
    fields: [APIKEY, BASEURL, { key: "model", type: "text" }, { key: "voice", type: "text" }],
  },
  {
    serialName: "gemini",
    label: "Gemini TTS",
    fields: [APIKEY, BASEURL, { key: "model", type: "text" }, { key: "voiceName", type: "text" }],
  },
  {
    serialName: "system",
    label: "System TTS",
    fields: [
      { key: "speechRate", type: "number" },
      { key: "pitch", type: "number" },
    ],
  },
  {
    serialName: "minimax",
    label: "MiniMax TTS",
    fields: [
      APIKEY,
      BASEURL,
      { key: "model", type: "text" },
      { key: "voiceId", type: "text" },
      { key: "speed", type: "number" },
    ],
  },
  {
    serialName: "qwen",
    label: "Qwen TTS",
    fields: [
      APIKEY,
      BASEURL,
      { key: "model", type: "text" },
      { key: "voice", type: "text" },
      { key: "format", type: "select", options: ["wav", "mp3", "pcm"] },
      { key: "sampleRate", type: "number" },
    ],
  },
  {
    serialName: "groq",
    label: "Groq TTS",
    fields: [APIKEY, BASEURL, { key: "model", type: "text" }, { key: "voice", type: "text" }],
  },
  {
    serialName: "xai",
    label: "xAI TTS",
    fields: [APIKEY, BASEURL, { key: "voiceId", type: "text" }, { key: "language", type: "text" }],
  },
  {
    serialName: "mimo",
    label: "MiMo TTS",
    fields: [APIKEY, BASEURL, { key: "model", type: "text" }, { key: "voice", type: "text" }],
  },
  {
    serialName: "elevenlabs",
    label: "ElevenLabs TTS",
    fields: [
      APIKEY,
      BASEURL,
      { key: "model", type: "text" },
      { key: "voiceId", type: "text" },
      { key: "stability", type: "number" },
      { key: "similarityBoost", type: "number" },
    ],
  },
  {
    serialName: "step",
    label: "Step TTS",
    fields: [
      APIKEY,
      BASEURL,
      { key: "model", type: "text" },
      { key: "voice", type: "text" },
      {
        key: "responseFormat",
        type: "select",
        options: ["mp3", "wav", "pcm", "opus", "flac"],
      },
      { key: "speed", type: "number" },
      { key: "volume", type: "number" },
      { key: "sampleRate", type: "number" },
      { key: "instruction", type: "textarea" },
    ],
  },
  {
    serialName: "fish-audio",
    label: "Fish Audio TTS",
    fields: [
      APIKEY,
      BASEURL,
      { key: "model", type: "text" },
      { key: "referenceId", type: "text" },
      { key: "temperature", type: "number" },
      { key: "speed", type: "number" },
      { key: "format", type: "select", options: ["mp3", "wav", "pcm"] },
      { key: "topP", type: "number" },
      { key: "chunkLength", type: "number" },
      { key: "normalize", type: "switch" },
      { key: "latency", type: "select", options: ["normal", "balanced"] },
    ],
  },
  {
    serialName: "volcengine",
    label: "Volcengine TTS",
    fields: [
      APIKEY,
      BASEURL,
      { key: "resourceId", type: "text" },
      { key: "speaker", type: "text" },
      { key: "speechRate", type: "number" },
    ],
  },
  {
    serialName: "deepseek",
    label: "DeepSeek TTS",
    fields: [APIKEY, BASEURL, { key: "voiceId", type: "select", options: ["stella", "tide"] }],
  },
];

const ASR_TYPES: SpeechTypeDef[] = [
  {
    serialName: "openai_realtime",
    label: "OpenAI Realtime ASR",
    fields: [
      APIKEY,
      { key: "websocketUrl", type: "text" },
      { key: "model", type: "text" },
      { key: "language", type: "text" },
      { key: "prompt", type: "textarea" },
      { key: "sampleRate", type: "number" },
      { key: "vadThreshold", type: "number" },
      { key: "prefixPaddingMs", type: "number" },
      { key: "silenceDurationMs", type: "number" },
    ],
  },
  {
    serialName: "dashscope",
    label: "DashScope ASR",
    fields: [
      APIKEY,
      { key: "websocketUrl", type: "text" },
      { key: "model", type: "text" },
      { key: "language", type: "text" },
      { key: "sampleRate", type: "number" },
      { key: "vadThreshold", type: "number" },
      { key: "silenceDurationMs", type: "number" },
    ],
  },
  {
    serialName: "volcengine",
    label: "Volcengine ASR",
    fields: [
      APIKEY,
      { key: "websocketUrl", type: "text" },
      { key: "resourceId", type: "text" },
      { key: "language", type: "text" },
      { key: "silenceDurationMs", type: "number" },
    ],
  },
  {
    serialName: "mimo",
    label: "MiMo ASR",
    fields: [
      APIKEY,
      BASEURL,
      { key: "model", type: "text" },
      { key: "language", type: "select", options: ["auto", "zh", "en"] },
      { key: "sampleRate", type: "number" },
      { key: "segmentDurationSec", type: "number" },
    ],
  },
  {
    serialName: "step",
    label: "Step ASR",
    fields: [
      APIKEY,
      BASEURL,
      { key: "model", type: "text" },
      { key: "language", type: "select", options: ["auto", "zh", "en"] },
      { key: "sampleRate", type: "number" },
      { key: "segmentDurationSec", type: "number" },
      { key: "enableItn", type: "switch" },
      { key: "enableTimestamp", type: "switch" },
    ],
  },
  {
    serialName: "deepseek",
    label: "DeepSeek ASR",
    fields: [
      APIKEY,
      BASEURL,
      { key: "sampleRate", type: "number" },
      { key: "segmentDurationSec", type: "number" },
    ],
  },
];

export default function SettingsSpeechPage() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const [tab, setTab] = React.useState<"tts" | "asr">("tts");
  const [editing, setEditing] = React.useState<{ index: number; isTts: boolean } | null>(null);
  const [addOpen, setAddOpen] = React.useState(false);
  const swipe = useSwipeTabs({
    count: 2,
    active: tab === "tts" ? 0 : 1,
    onSwipe: (next) => setTab(next === 0 ? "tts" : "asr"),
  });

  if (!settings) return null;

  const patch = async (fields: Record<string, unknown>) => {
    try {
      await patchSettings(fields);
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  const types = tab === "tts" ? TTS_TYPES : ASR_TYPES;
  const providers = (tab === "tts" ? settings.ttsProviders : settings.asrProviders) ?? [];

  const saveProviders = (list: unknown[]) =>
    patch(tab === "tts" ? { ttsProviders: list } : { asrProviders: list });

  return (
    <SettingsPageShell title={t("settings_page.entry_speech")}>
      <div className="flex gap-8 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {(["tts", "asr"] as const).map((tabId) => (
          <button
            key={tabId}
            type="button"
            className={
              "relative shrink-0 whitespace-nowrap px-3 py-2 text-sm transition-colors " +
              (tab === tabId ? "text-foreground" : "text-muted-foreground hover:text-foreground")
            }
            onClick={() => setTab(tabId)}
          >
            {t(`settings_page.speech_tab_${tabId}`)}
            {tab === tabId && (
              <motion.span
                layoutId="tab-underline-speech"
                className="absolute inset-x-1 bottom-0 h-[2px] rounded-full bg-primary"
                transition={{ type: "spring", stiffness: 550, damping: 42 }}
              />
            )}
          </button>
        ))}
      </div>

      <SwipeTrack swipe={swipe}>
        {(["tts", "asr"] as const).map((kind) => {
          const kindProviders =
            (kind === "tts" ? settings.ttsProviders : settings.asrProviders) ?? [];
          const kindSelectedId =
            kind === "tts"
              ? settings.selectedTTSProviderId
              : (settings.selectedASRProviderId ?? undefined);
          return (
            <div className="space-y-4" key={kind}>
              {kind === "tts" && (
                <div className="space-y-1">
                  <div className="flex items-center justify-between gap-4 px-4 py-3">
                    <div className="min-w-0 text-sm">{t("settings_page.tts_playback_speed")}</div>
                    <div className="flex items-center gap-2">
                      <input
                        type="range"
                        min={0.5}
                        max={2}
                        step={0.05}
                        defaultValue={String(settings.defaultTTSPlaybackSpeed ?? 1.0)}
                        key={String(settings.defaultTTSPlaybackSpeed ?? 1.0)}
                        className="w-36 accent-primary"
                        onChangeCapture={() => undefined}
                        onMouseUp={(event) =>
                          void patch({
                            defaultTTSPlaybackSpeed: Number(
                              (event.target as HTMLInputElement).value,
                            ),
                          })
                        }
                        onTouchEnd={(event) =>
                          void patch({
                            defaultTTSPlaybackSpeed: Number(
                              (event.target as HTMLInputElement).value,
                            ),
                          })
                        }
                      />
                      <span className="w-10 text-right text-xs text-muted-foreground">
                        {String(settings.defaultTTSPlaybackSpeed ?? 1.0)}x
                      </span>
                    </div>
                  </div>
                </div>
              )}

              <div className="flex justify-end">
                <Button size="sm" onClick={() => setAddOpen(true)}>
                  <Plus className="size-4" />
                  {t("settings_page.add")}
                </Button>
              </div>

              <div className="space-y-1">
                {kindProviders.length === 0 && (
                  <div className="px-4 py-3 text-sm text-muted-foreground">
                    {t("settings_page.speech_no_providers")}
                  </div>
                )}
                {kindProviders.map((provider, index) => {
                  const isSelected = provider.id === kindSelectedId;
                  return (
                    <div
                      key={provider.id}
                      className={
                        "flex items-center gap-3 rounded-xl px-4 py-3 transition-colors hover:bg-accent/50 " +
                        (isSelected ? "bg-primary/5" : "")
                      }
                    >
                      <button
                        type="button"
                        className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 text-left"
                        onClick={() =>
                          void patch(
                            kind === "tts"
                              ? { selectedTTSProviderId: provider.id }
                              : { selectedASRProviderId: provider.id },
                          )
                        }
                      >
                        <span
                          className={
                            "flex size-4 shrink-0 items-center justify-center rounded-full border-2 " +
                            (isSelected ? "border-primary" : "border-muted-foreground/50")
                          }
                        >
                          {isSelected && <span className="size-2 rounded-full bg-primary" />}
                        </span>
                        <div className="min-w-0">
                          <div className="truncate text-sm">{provider.name || provider.type}</div>
                          <div className="truncate text-xs text-muted-foreground">
                            {String(provider.type ?? "")}
                          </div>
                        </div>
                      </button>
                      <Button
                        variant="ghost"
                        size="icon"
                        className="text-destructive"
                        onClick={() => {
                          const next = kindProviders.filter((_, i) => i !== index);
                          const nextSelected =
                            isSelected && next.length > 0
                              ? next[0].id
                              : isSelected
                                ? null
                                : kindSelectedId;
                          void patch(
                            kind === "tts"
                              ? {
                                  ttsProviders: next,
                                  selectedTTSProviderId: nextSelected ?? undefined,
                                }
                              : { asrProviders: next, selectedASRProviderId: nextSelected },
                          );
                        }}
                      >
                        <Trash2 className="size-4" />
                      </Button>
                    </div>
                  );
                })}
              </div>

              <div className="flex items-center gap-2 px-1 text-xs text-muted-foreground">
                <Volume2 className="size-3.5" />
                {t("settings_page.speech_test_placeholder")}
              </div>
            </div>
          );
        })}
      </SwipeTrack>

      {editing && providers[editing.index] && (
        <ProviderEditDialog
          provider={providers[editing.index]}
          types={types}
          onClose={() => setEditing(null)}
          onSave={(next) => {
            void saveProviders(providers.map((p, i) => (i === editing.index ? next : p)));
            setEditing(null);
          }}
        />
      )}

      {addOpen && (
        <AddProviderDialog
          types={types}
          onClose={() => setAddOpen(false)}
          onPick={(def) => {
            const provider = { id: newId(), name: def.label, type: def.serialName };
            setAddOpen(false);
            void saveProviders([...providers, provider]).then(() =>
              setEditing({ index: providers.length, isTts: tab === "tts" }),
            );
          }}
        />
      )}
    </SettingsPageShell>
  );
}

function ProviderEditDialog({
  provider,
  types,
  onClose,
  onSave,
}: {
  provider: TtsProviderProfile | AsrProviderProfile;
  types: SpeechTypeDef[];
  onClose: () => void;
  onSave: (provider: TtsProviderProfile | AsrProviderProfile) => void;
}) {
  const { t } = useTranslation();
  const [draft, setDraft] = React.useState({ ...provider });
  const def = types.find((d) => d.serialName === provider.type);

  const patch = (fields: Record<string, unknown>) =>
    setDraft((current) => ({ ...current, ...fields }));
  const labelOf = (key: string) => t(`settings_page.search_field_${key}`, key);

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[85svh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{def?.label ?? String(provider.type)}</DialogTitle>
        </DialogHeader>
        <div className="space-y-3">
          <label className="block">
            <span className="mb-1 block text-sm text-muted-foreground">
              {t("settings_page.name")}
            </span>
            <Input
              defaultValue={draft.name}
              key={`name-${draft.id}`}
              onBlur={(event) => patch({ name: event.target.value })}
            />
          </label>
          {def?.fields.map((field) => {
            const current = draft[field.key];
            switch (field.type) {
              case "switch":
                return (
                  <SwitchRow
                    key={field.key}
                    label={labelOf(field.key)}
                    checked={Boolean(current)}
                    onCheckedChange={(checked) => patch({ [field.key]: checked })}
                  />
                );
              case "select":
                return (
                  <label key={field.key} className="block">
                    <span className="mb-1 block text-sm text-muted-foreground">
                      {labelOf(field.key)}
                    </span>
                    <select
                      className="lw-select w-full"
                      value={String(current ?? field.options?.[0])}
                      onChange={(event) => patch({ [field.key]: event.target.value })}
                    >
                      {field.options?.map((option) => (
                        <option key={option} value={option}>
                          {option}
                        </option>
                      ))}
                    </select>
                  </label>
                );
              case "textarea":
                return (
                  <label key={field.key} className="block">
                    <span className="mb-1 block text-sm text-muted-foreground">
                      {labelOf(field.key)}
                    </span>
                    <textarea
                      className="w-full rounded-none border-b border-input/50 bg-transparent px-3 py-2 font-mono text-xs outline-none hover:border-input focus-visible:border-primary"
                      rows={4}
                      defaultValue={String(current ?? "")}
                      key={`${field.key}-${draft.id}`}
                      onBlur={(event) => patch({ [field.key]: event.target.value })}
                    />
                  </label>
                );
              case "number":
                return (
                  <label key={field.key} className="block">
                    <span className="mb-1 block text-sm text-muted-foreground">
                      {labelOf(field.key)}
                    </span>
                    <Input
                      type="number"
                      defaultValue={current == null ? "" : String(current)}
                      onBlur={(event) =>
                        patch({
                          [field.key]:
                            event.target.value === "" ? null : Number(event.target.value),
                        })
                      }
                    />
                  </label>
                );
              default:
                return (
                  <label key={field.key} className="block">
                    <span className="mb-1 block text-sm text-muted-foreground">
                      {labelOf(field.key)}
                    </span>
                    <Input
                      type={field.type === "password" ? "password" : "text"}
                      defaultValue={String(current ?? "")}
                      key={`${field.key}-${draft.id}`}
                      onBlur={(event) => patch({ [field.key]: event.target.value })}
                    />
                  </label>
                );
            }
          })}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("settings_page.cancel")}
          </Button>
          <Button onClick={() => onSave(draft)}>{t("settings_page.save")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function AddProviderDialog({
  types,
  onClose,
  onPick,
}: {
  types: SpeechTypeDef[];
  onClose: () => void;
  onPick: (def: SpeechTypeDef) => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[85svh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{t("settings_page.speech_add_title")}</DialogTitle>
        </DialogHeader>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
          {types.map((def) => (
            <button
              key={def.serialName}
              type="button"
              className="rounded-xl px-3 py-2.5 text-left text-sm hover:bg-accent/50"
              onClick={() => onPick(def)}
            >
              {def.label}
            </button>
          ))}
        </div>
      </DialogContent>
    </Dialog>
  );
}
