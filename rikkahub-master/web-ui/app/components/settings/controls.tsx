import * as React from "react";

import { toast } from "sonner";
import { useTranslation } from "react-i18next";

import { patchErrorMessage } from "~/lib/settings-patch";
import { useSettingsStore } from "~/stores";
import type { ModelType, ProviderProfile } from "~/types";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "~/components/ui/select";

export const REASONING_LEVELS = ["off", "auto", "low", "medium", "high", "xhigh", "max"] as const;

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
          {allowClear && <SelectItem value="__none__">{clearLabel ?? t("settings_page.not_set")}</SelectItem>}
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
