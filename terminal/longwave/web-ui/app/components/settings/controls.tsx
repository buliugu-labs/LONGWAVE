import * as React from "react";

import { toast } from "sonner";
import { useTranslation } from "react-i18next";

import { patchErrorMessage } from "~/lib/settings-patch";
import { cn } from "~/lib/utils";
import { useSettingsStore } from "~/stores";
import type { ModelType, ProviderProfile } from "~/types";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "~/components/ui/select";
import { Slider } from "~/components/ui/slider";

export const REASONING_LEVELS = ["off", "auto", "low", "medium", "high", "xhigh", "max"] as const;

/** 设置页里的滑条行（标题 + 当前值 + 滑条），替代旧的原生 range / 下拉 */
export function SettingsSliderRow({
  label,
  description,
  valueLabel,
  children,
}: {
  label: string;
  description?: string;
  valueLabel?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <div className="px-4 py-3">
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <div className="text-sm">{label}</div>
          {description && <div className="mt-0.5 text-xs text-muted-foreground">{description}</div>}
        </div>
        {valueLabel != null && (
          <span className="shrink-0 text-xs tabular-nums text-muted-foreground">{valueLabel}</span>
        )}
      </div>
      <div className="mt-3 pb-1">{children}</div>
    </div>
  );
}

/** 任意离散选项滑条（拖动只改本地值，松手才提交，避免拖动时刷接口） */
export function SettingsDiscreteSliderRow({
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
  const index = Math.max(
    0,
    options.findIndex((option) => option.value === value),
  );
  const [local, setLocal] = React.useState(index);

  React.useEffect(() => {
    setLocal(index);
  }, [index]);

  const current = options[local] ?? options[0];
  return (
    <SettingsSliderRow label={label} description={description} valueLabel={current?.label}>
      <Slider
        min={0}
        max={Math.max(0, options.length - 1)}
        step={1}
        value={[local]}
        onValueChange={([next]) => setLocal(next)}
        onValueCommit={([next]) => {
          const nextValue = options[next]?.value;
          if (nextValue !== undefined && nextValue !== value) onChange(nextValue);
        }}
      />
    </SettingsSliderRow>
  );
}

/** 思考档位滑条（off / auto / low / medium / high / xhigh / max） */
export function ReasoningLevelSliderRow({
  label,
  description,
  value,
  onChange,
}: {
  label: string;
  description?: string;
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <SettingsDiscreteSliderRow
      label={label}
      description={description}
      value={value}
      options={REASONING_LEVELS.map((level) => ({ value: level, label: level }))}
      onChange={onChange}
    />
  );
}

export interface ModelOption {
  id: string;
  label: string;
  providerName: string;
}

export function collectModels(providers: ProviderProfile[], type?: ModelType): ModelOption[] {
  return providers.flatMap((provider) =>
    (provider.models ?? [])
      .filter((model) => (type ? model.type === type : true))
      .map((model) => ({
        id: model.id,
        label: model.displayName || model.modelId,
        providerName: provider.name,
      })),
  );
}

/** 模型下拉（空值可选时 placeholder 显示"未设置"） */
export function SettingsModelSelect({
  value,
  type,
  allowClear,
  clearLabel,
  onPatch,
}: {
  value?: string | null;
  type?: ModelType;
  allowClear?: boolean;
  clearLabel?: string;
  onPatch: (modelId: string | null) => Promise<unknown> | void;
}) {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const models = collectModels(settings?.providers ?? [], type);
  const [pending, setPending] = React.useState(false);

  const handleChange = async (next: string) => {
    setPending(true);
    try {
      await onPatch(next === "__none__" ? null : next);
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    } finally {
      setPending(false);
    }
  };

  const selected = value ? models.find((m) => m.id === value) : undefined;

  return (
    <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3">
      <Select
        value={value || undefined}
        disabled={pending}
        onValueChange={(next) => void handleChange(next)}
      >
        <SelectTrigger className="w-64">
          <SelectValue placeholder={t("settings_page.select_model")}>
            {selected ? `${selected.label} (${selected.providerName})` : undefined}
          </SelectValue>
        </SelectTrigger>
        <SelectContent>
          {allowClear && (
            <SelectItem value="__none__">{clearLabel ?? t("settings_page.not_set")}</SelectItem>
          )}
          {models.map((model) => (
            <SelectItem key={model.id} value={model.id}>
              {model.label} ({model.providerName})
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  );
}

/** 统一的自绘下拉：替代原生 <select>（WebView 里原生 select 会弹 Android 系统选择器） */
export function SettingsSelect({
  value,
  options,
  onChange,
  disabled,
  placeholder,
  triggerClassName,
  contentClassName,
  "aria-label": ariaLabel,
}: {
  value: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
  disabled?: boolean;
  placeholder?: string;
  triggerClassName?: string;
  contentClassName?: string;
  "aria-label"?: string;
}) {
  return (
    <Select value={value} onValueChange={onChange} disabled={disabled}>
      <SelectTrigger className={cn("min-w-0", triggerClassName)} aria-label={ariaLabel}>
        <SelectValue placeholder={placeholder} />
      </SelectTrigger>
      <SelectContent
        position="popper"
        align="end"
        className={cn("min-w-[var(--radix-select-trigger-width)]", contentClassName)}
      >
        {options.map((option) => (
          <SelectItem key={option.value} value={option.value}>
            {option.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

export function SettingsSelectRow({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3">
      <div className="min-w-0 text-sm">{label}</div>
      <SettingsSelect value={value} options={options} onChange={onChange} />
    </div>
  );
}
