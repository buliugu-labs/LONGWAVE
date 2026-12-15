import * as React from "react";

import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { SettingsPageShell } from "~/components/settings/menu";
import { SettingsSelect, SettingsSliderRow } from "~/components/settings/controls";
import { Slider } from "~/components/ui/slider";
import { SwipeTrack, useSwipeTabs } from "~/components/settings/swipe-track";
import { NumberFieldRow, SwitchRow } from "~/lib/assistant-editor";
import { patchErrorMessage, patchSettings } from "~/lib/settings-patch";
import { useSettingsStore } from "~/stores";
import type { Settings } from "~/types";
import { Input } from "~/components/ui/input";
import { motion } from "motion/react";

type PrefsTabId = "general" | "ui" | "network";

const TABS: PrefsTabId[] = ["general", "ui", "network"];

export default function SettingsPrefsPage() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const [tab, setTab] = React.useState<PrefsTabId>("general");
  const swipe = useSwipeTabs({
    count: TABS.length,
    active: TABS.indexOf(tab),
    onSwipe: (next) => setTab(TABS[next]),
  });

  if (!settings) return null;

  const patch = async (fields: Record<string, unknown>) => {
    try {
      await patchSettings(fields);
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  const patchDisplay = async (field: string, value: unknown) => {
    await patch({ displaySetting: { ...settings.displaySetting, [field]: value } });
  };

  const network = settings.networkSetting ?? {
    userAgent: "",
    proxyUrl: "",
    proxyUsername: "",
    proxyPassword: "",
    enableAutoRetry: true,
  };

  return (
    <SettingsPageShell title={t("settings_page.entry_prefs")}>
      <div className="flex gap-8 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {(["general", "ui", "network"] as PrefsTabId[]).map((tabId) => (
          <button
            key={tabId}
            type="button"
            className={
              "relative shrink-0 whitespace-nowrap px-3 py-2 text-sm transition-colors mob:min-h-10 " +
              (tab === tabId ? "text-foreground" : "text-muted-foreground hover:text-foreground")
            }
            onClick={() => setTab(tabId)}
          >
            {t(`settings_page.prefs_tab_${tabId}`)}
            {tab === tabId && (
              <motion.span
                layoutId="tab-underline-prefs"
                className="absolute inset-x-1 bottom-0 h-[2px] rounded-full bg-primary"
                transition={{ type: "spring", stiffness: 550, damping: 42 }}
              />
            )}
          </button>
        ))}
      </div>

      <SwipeTrack swipe={swipe}>
        <div className="space-y-1">
          <SwitchRow
            label={t("settings_page.send_on_enter")}
            checked={Boolean(settings.displaySetting.sendOnEnter)}
            onCheckedChange={(checked) => void patchDisplay("sendOnEnter", checked)}
          />
          <SwitchRow
            label={t("settings_page.auto_compress")}
            description={t("settings_page.auto_compress_desc")}
            checked={settings.enableAutoCompress !== false}
            onCheckedChange={(checked) => void patch({ enableAutoCompress: checked })}
          />
          <SwitchRow
            label={t("settings_page.skip_crop_image")}
            description={t("settings_page.skip_crop_image_desc")}
            checked={settings.displaySetting.skipCropImage !== false}
            onCheckedChange={(checked) => void patchDisplay("skipCropImage", checked)}
          />
          <SwitchRow
            label={t("settings_page.developer_mode")}
            description={t("settings_page.developer_mode_desc")}
            checked={Boolean(settings.developerMode)}
            onCheckedChange={(checked) => void patch({ developerMode: checked })}
          />
          <div className="flex items-center justify-between gap-4 px-4 py-3">
            <div className="min-w-0">
              <div className="text-sm">{t("settings_page.desktop_close_behavior")}</div>
              <div className="text-xs text-muted-foreground">
                {t("settings_page.desktop_close_behavior_desc")}
              </div>
            </div>
            <SettingsSelect
              triggerClassName="shrink-0"
              value={settings.desktopCloseBehavior ?? "ASK"}
              options={[
                { value: "ASK", label: t("settings_page.desktop_close_behavior_ask") },
                { value: "QUIT", label: t("settings_page.desktop_close_behavior_quit") },
                { value: "TRAY", label: t("settings_page.desktop_close_behavior_tray") },
              ]}
              onChange={(value) => void patch({ desktopCloseBehavior: value })}
            />
          </div>
        </div>

        <div className="space-y-4">
          <UiSection settings={settings} patchDisplay={patchDisplay} />
        </div>

        <div className="space-y-4">
          <div className="space-y-1">
            <NetworkTextField
              label="User-Agent"
              value={network.userAgent}
              onSave={(value) => void patch({ networkSetting: { ...network, userAgent: value } })}
            />
            <NetworkTextField
              label={t("settings_page.proxy_url")}
              value={network.proxyUrl}
              onSave={(value) => void patch({ networkSetting: { ...network, proxyUrl: value } })}
            />
            <NetworkTextField
              label={t("settings_page.proxy_username")}
              value={network.proxyUsername}
              onSave={(value) =>
                void patch({ networkSetting: { ...network, proxyUsername: value } })
              }
            />
            <NetworkTextField
              label={t("settings_page.proxy_password")}
              value={network.proxyPassword}
              password
              onSave={(value) =>
                void patch({ networkSetting: { ...network, proxyPassword: value } })
              }
            />
          </div>
          <div className="space-y-1">
            <SwitchRow
              label={t("settings_page.auto_retry")}
              description={t("settings_page.auto_retry_desc")}
              checked={network.enableAutoRetry !== false}
              onCheckedChange={(checked) =>
                void patch({ networkSetting: { ...network, enableAutoRetry: checked } })
              }
            />
          </div>
        </div>
      </SwipeTrack>
    </SettingsPageShell>
  );
}

const UI_SWITCHES = [
  "showModelName",
  "showModelIcon",
  "showTokenUsage",
  "showThinkingContent",
  "autoCloseThinking",
  "codeBlockAutoWrap",
  "codeBlockAutoCollapse",
  "showLineNumbers",
  "enableAutoScroll",
  "enableLatexRendering",
  "enableQuoteHighlight",
  "enableBlurEffect",
  "showUserAvatar",
  "showAssistantBubble",
  "splitAssistantBubbleByParagraph",
  "pasteLongTextAsFile",
] as const;

const UI_DEFAULT_TRUE: ReadonlySet<string> = new Set([
  "showModelName",
  "showModelIcon",
  "showTokenUsage",
  "showThinkingContent",
  "autoCloseThinking",
  "enableAutoScroll",
  "enableLatexRendering",
  "showUserAvatar",
]);

function UiSection({
  settings,
  patchDisplay,
}: {
  settings: Settings;
  patchDisplay: (field: string, value: unknown) => Promise<void>;
}) {
  const { t } = useTranslation();
  const display = settings.displaySetting;

  return (
    <>
      <div className="space-y-1">
        {UI_SWITCHES.map((field) => (
          <SwitchRow
            key={field}
            label={t(`settings_page.display_${field}`, field)}
            checked={
              UI_DEFAULT_TRUE.has(field) ? display[field] !== false : Boolean(display[field])
            }
            onCheckedChange={(checked) => void patchDisplay(field, checked)}
          />
        ))}
      </div>

      <div className="space-y-1">
        <div className="flex items-center justify-between px-4 py-3">
          <span className="text-sm">{t("settings_page.background_effect_type")}</span>
          <SettingsSelect
            value={String(display.backgroundEffectType ?? "BLUR")}
            options={[
              { value: "BLUR", label: t("settings_page.background_effect_blur") },
              { value: "GLESS", label: t("settings_page.background_effect_glass") },
            ]}
            onChange={(value) => void patchDisplay("backgroundEffectType", value)}
          />
        </div>
        <PrefSliderRow
          label={t("settings_page.font_size_ratio")}
          value={Number(display.fontSizeRatio ?? 1)}
          min={0.8}
          max={1.4}
          step={0.05}
          format={(value) => `${Number(value.toFixed(2))}x`}
          onCommit={(value) => void patchDisplay("fontSizeRatio", value)}
        />
        <PrefSliderRow
          label={t("settings_page.font_weight")}
          value={Number(display.fontWeight ?? 400)}
          min={300}
          max={600}
          step={100}
          format={(value) => t(`settings_page.font_weight_${fontWeightKey(value)}`)}
          onCommit={(value) => void patchDisplay("fontWeight", value)}
        />
        <NumberFieldRow
          label={t("settings_page.paste_long_text_threshold")}
          min={100}
          value={display.pasteLongTextThreshold}
          onSave={(value) => void patchDisplay("pasteLongTextThreshold", value ?? 1000)}
        />
      </div>
    </>
  );
}

function fontWeightKey(value: number): "light" | "normal" | "medium" | "bold" {
  if (value <= 350) return "light";
  if (value <= 450) return "normal";
  if (value <= 550) return "medium";
  return "bold";
}

function PrefSliderRow({
  label,
  value,
  min,
  max,
  step,
  format,
  onCommit,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  format: (value: number) => string;
  onCommit: (value: number) => void;
}) {
  const [local, setLocal] = React.useState(value);
  React.useEffect(() => {
    setLocal(value);
  }, [value]);
  return (
    <SettingsSliderRow label={label} valueLabel={format(local)}>
      <Slider
        min={min}
        max={max}
        step={step}
        value={[local]}
        onValueChange={([next]) => setLocal(next)}
        onValueCommit={([next]) => {
          if (next !== value) onCommit(next);
        }}
      />
    </SettingsSliderRow>
  );
}

function NetworkTextField({
  label,
  value,
  password,
  onSave,
}: {
  label: string;
  value: string;
  password?: boolean;
  onSave: (value: string) => void;
}) {
  return (
    <div className="flex items-center justify-between gap-4 px-4 py-2.5">
      <span className="shrink-0 text-sm text-muted-foreground">{label}</span>
      <Input
        type={password ? "password" : "text"}
        className="max-w-72"
        defaultValue={value}
        key={`${label}-${value}`}
        onBlur={(event) => {
          if (event.target.value !== value) onSave(event.target.value);
        }}
      />
    </div>
  );
}
