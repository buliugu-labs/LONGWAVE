import * as React from "react";

import { Check, Edit2, Plus, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { SettingsPageShell } from "~/components/settings/menu";
import { SwitchRow } from "~/lib/assistant-editor";
import { SettingsSliderRow } from "~/components/settings/controls";
import { Slider } from "~/components/ui/slider";
import { PRESET_THEMES, PRESET_THEME_IDS } from "~/lib/theme-presets";
import { patchErrorMessage, patchSettings } from "~/lib/settings-patch";
import { useSettingsStore } from "~/stores";
import type { CustomTheme } from "~/types";
import { useTheme, type ThemeMode } from "~/components/theme-provider";
import { Button } from "~/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";
import { Input } from "~/components/ui/input";

function newId(): string {
  return crypto.randomUUID();
}

const COLOR_MODES: ThemeMode[] = ["system", "light", "dark"];

function fontWeightKey(value: number): "light" | "normal" | "medium" | "bold" {
  if (value <= 350) return "light";
  if (value <= 450) return "normal";
  if (value <= 550) return "medium";
  return "bold";
}

function FontSliderRow({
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

function hexToArgb(hex: string): number {
  // "#rrggbb" -> 0xFFrrggbb
  return parseInt("FF" + hex.replace("#", ""), 16);
}

function argbToHex(argb: number | undefined, fallback: string): string {
  if (argb == null) return fallback;
  return `#${(argb >>> 0).toString(16).padStart(8, "0").slice(2)}`;
}

export default function SettingsThemePage() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const { theme, setTheme } = useTheme();
  const [editing, setEditing] = React.useState<CustomTheme | null>(null);
  const [createOpen, setCreateOpen] = React.useState(false);

  // 明暗模式只存在浏览器 localStorage 里，桌面原生对话框读不到；镜像一份进设置供其取用。
  // 进页面时先对齐一次（老数据可能还没镜像过），之后随用户切换同步。
  React.useEffect(() => {
    if (!settings) return;
    const expected = theme.toUpperCase();
    if (settings.desktopThemeMode !== expected) {
      void patchSettings({ desktopThemeMode: expected }).catch(() => null);
    }
  }, [theme, settings?.desktopThemeMode]);

  if (!settings) return null;

  const patch = async (fields: Record<string, unknown>) => {
    try {
      await patchSettings(fields);
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  const patchDisplay = async (field: string, value: unknown) => {
    await patch({ displaySetting: { ...(settings.displaySetting ?? {}), [field]: value } });
  };

  const customThemes = settings.customThemes ?? [];

  const handleDeleteCustom = (custom: CustomTheme) => {
    const next = customThemes.filter((c) => c.id !== custom.id);
    const fields: Record<string, unknown> = { customThemes: next };
    if (settings.themeId === custom.id) fields.themeId = "minimal";
    void patch(fields);
  };

  return (
    <SettingsPageShell title={t("settings_page.entry_theme")}>
      <div className="space-y-1">
        <div className="flex items-center justify-between px-4 py-3">
          <span className="text-sm">{t("settings_page.color_mode")}</span>
          <div className="flex gap-1">
            {COLOR_MODES.map((mode) => (
              <button
                key={mode}
                type="button"
                className={
                  "rounded-md px-3 py-1 text-xs transition-colors " +
                  (theme === mode
                    ? "bg-accent text-foreground"
                    : "text-muted-foreground hover:bg-accent/50")
                }
                onClick={() => {
                  setTheme(mode);
                  void patch({ desktopThemeMode: mode.toUpperCase() });
                }}
              >
                {t(`settings_page.color_mode_${mode}`)}
              </button>
            ))}
          </div>
        </div>
        <SwitchRow
          label={t("settings_page.dynamic_color")}
          description={t("settings_page.dynamic_color_desc")}
          checked={settings.dynamicColor !== false}
          onCheckedChange={(checked) => void patch({ dynamicColor: checked })}
        />
      </div>

      <section className="space-y-2">
        <h2 className="px-1 text-sm font-medium text-muted-foreground">
          {t("settings_page.font_section")}
        </h2>
        <FontSliderRow
          label={t("settings_page.font_size_ratio")}
          value={Number(settings.displaySetting?.fontSizeRatio ?? 1)}
          min={0.8}
          max={1.4}
          step={0.05}
          format={(value) => `${Number(value.toFixed(2))}x`}
          onCommit={(value) => void patchDisplay("fontSizeRatio", value)}
        />
        <FontSliderRow
          label={t("settings_page.font_weight")}
          value={Number(settings.displaySetting?.fontWeight ?? 400)}
          min={300}
          max={600}
          step={100}
          format={(value) => t(`settings_page.font_weight_${fontWeightKey(value)}`)}
          onCommit={(value) => void patchDisplay("fontWeight", value)}
        />
      </section>

      <section className="space-y-2">
        <h2 className="px-1 text-sm font-medium text-muted-foreground">
          {t("settings_page.preset_themes")}
        </h2>
        <div className="grid grid-cols-2 gap-2">
          {PRESET_THEME_IDS.map((id) => {
            const selected = settings.themeId === id;
            const preview = PRESET_THEMES[id]?.light;
            return (
              <button
                key={id}
                type="button"
                className={
                  "relative rounded-card border p-3 text-left transition-colors " +
                  (selected
                    ? "border-primary ring-2 ring-ring/40"
                    : "border-border hover:bg-accent/50")
                }
                onClick={() => void patch({ themeId: id })}
              >
                <div className="flex gap-1.5">
                  <span
                    className="size-6 rounded-full border border-black/10"
                    style={{ background: preview?.["--primary"] }}
                  />
                  <span
                    className="size-6 rounded-full border border-black/10"
                    style={{ background: preview?.["--secondary"] }}
                  />
                  <span
                    className="size-6 rounded-full border border-black/10"
                    style={{ background: preview?.["--tertiary"] ?? preview?.["--accent"] }}
                  />
                </div>
                <div className="mt-2 text-sm">{t(`settings_page.theme_${id}`)}</div>
                {selected && <Check className="absolute right-2 top-2 size-4 text-primary" />}
              </button>
            );
          })}
        </div>
      </section>

      <section className="space-y-2">
        <div className="flex items-center justify-between px-1">
          <h2 className="text-sm font-medium text-muted-foreground">
            {t("settings_page.custom_themes")}
          </h2>
          <Button variant="outline" size="sm" onClick={() => setCreateOpen(true)}>
            <Plus className="size-4" />
            {t("settings_page.add")}
          </Button>
        </div>
        <div className="grid grid-cols-3 gap-2 sm:grid-cols-4">
          {customThemes.map((custom) => {
            const selected = settings.themeId === custom.id;
            return (
              <div
                key={custom.id}
                className={
                  "relative rounded-card border p-3 " +
                  (selected ? "border-primary ring-2 ring-ring/40" : "border-border")
                }
              >
                <button
                  type="button"
                  className="block w-full text-left"
                  onClick={() => void patch({ themeId: custom.id })}
                >
                  <div className="flex gap-1.5">
                    <span
                      className="size-6 rounded-full border border-black/10"
                      style={{ background: argbToHex(custom.primaryColorArgb, "#6750A4") }}
                    />
                    <span
                      className="size-6 rounded-full border border-black/10"
                      style={{
                        background: argbToHex(custom.secondaryColorArgb ?? undefined, "#9B8DAA"),
                      }}
                    />
                    <span
                      className="size-6 rounded-full border border-black/10"
                      style={{
                        background: argbToHex(custom.tertiaryColorArgb ?? undefined, "#BFA46E"),
                      }}
                    />
                  </div>
                  <div className="mt-2 truncate text-sm">
                    {custom.name || custom.id.slice(0, 6)}
                  </div>
                </button>
                <div className="absolute right-1 top-1 flex">
                  <Button
                    variant="ghost"
                    size="icon"
                    className="size-7"
                    onClick={() => setEditing(custom)}
                  >
                    <Edit2 className="size-3.5" />
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon"
                    className="size-7 text-destructive"
                    onClick={() => handleDeleteCustom(custom)}
                  >
                    <Trash2 className="size-3.5" />
                  </Button>
                </div>
              </div>
            );
          })}
        </div>
      </section>

      {(editing || createOpen) && (
        <CustomThemeDialog
          initial={editing}
          onClose={() => {
            setEditing(null);
            setCreateOpen(false);
          }}
          onSave={(custom) => {
            const next = editing
              ? customThemes.map((c) => (c.id === custom.id ? custom : c))
              : [...customThemes, custom];
            void patch({ customThemes: next }).then(() => {
              if (!editing) void patch({ themeId: custom.id });
            });
            setEditing(null);
            setCreateOpen(false);
          }}
        />
      )}
    </SettingsPageShell>
  );
}

function CustomThemeDialog({
  initial,
  onClose,
  onSave,
}: {
  initial: CustomTheme | null;
  onClose: () => void;
  onSave: (custom: CustomTheme) => void;
}) {
  const { t } = useTranslation();
  const [draft, setDraft] = React.useState<CustomTheme>(
    initial ?? { id: newId(), name: "", primaryColorArgb: hexToArgb("#6750A4") },
  );

  const colorRows: Array<{ key: keyof CustomTheme; label: string; fallback: string }> = [
    { key: "primaryColorArgb", label: t("settings_page.theme_primary_color"), fallback: "#6750A4" },
    {
      key: "secondaryColorArgb",
      label: t("settings_page.theme_secondary_color"),
      fallback: "#9B8DAA",
    },
    {
      key: "tertiaryColorArgb",
      label: t("settings_page.theme_tertiary_color"),
      fallback: "#BFA46E",
    },
  ];

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{initial ? t("settings_page.edit") : t("settings_page.add")}</DialogTitle>
        </DialogHeader>
        <div className="space-y-3">
          <label className="block">
            <span className="mb-1 block text-sm text-muted-foreground">
              {t("settings_page.name")}
            </span>
            <Input
              defaultValue={draft.name}
              onBlur={(event) => setDraft((current) => ({ ...current, name: event.target.value }))}
            />
          </label>
          {colorRows.map((row) => (
            <div key={String(row.key)} className="flex items-center justify-between gap-3">
              <span className="text-sm text-muted-foreground">{row.label}</span>
              <input
                type="color"
                className="h-9 w-16 cursor-pointer rounded-lg border border-input bg-transparent"
                defaultValue={argbToHex(draft[row.key] as number | undefined, row.fallback)}
                onChange={(event) =>
                  setDraft((current) => ({ ...current, [row.key]: hexToArgb(event.target.value) }))
                }
              />
            </div>
          ))}
          <div className="text-xs text-muted-foreground">
            {t("settings_page.theme_custom_hint")}
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("settings_page.cancel")}
          </Button>
          <Button onClick={() => onSave(draft)} disabled={!draft.name.trim()}>
            {t("settings_page.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
