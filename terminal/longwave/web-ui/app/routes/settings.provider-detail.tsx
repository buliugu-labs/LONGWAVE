import * as React from "react";
import { Link, Navigate, useParams } from "react-router";

import { ArrowLeft, Loader2, Plus, RefreshCw, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { patchErrorMessage } from "~/lib/settings-patch";
import { useTerminalModeGuard } from "~/lib/terminal-mode";
import { confirmDialog } from "~/components/dialog-service";
import { SwipeTrack, useSwipeTabs } from "~/components/settings/swipe-track";
import api from "~/services/api";
import { useSettingsStore } from "~/stores";
import type { ProviderModel, ProviderProfile } from "~/types";
import { Button } from "~/components/ui/button";
import { Switch } from "~/components/ui/switch";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";
import { Input } from "~/components/ui/input";
import { motion } from "motion/react";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "~/components/ui/select";

function newId(): string {
  return crypto.randomUUID();
}

export default function SettingsProviderDetailPage() {
  // 终端模式下模型页暂且停用：直达/残留导航重定向回设置宫格
  useTerminalModeGuard();
  const { t } = useTranslation();
  const { providerId } = useParams<{ providerId: string }>();
  const settings = useSettingsStore((state) => state.settings);

  const stored = settings?.providers.find((p) => p.id === providerId) ?? null;
  // S4 电台镜像 provider：终端只读展示，编辑权在电台侧
  const mirror = stored?.lwStation === true;
  const [draft, setDraft] = React.useState<ProviderProfile | null>(null);
  const [dirty, setDirty] = React.useState(false);
  const [saving, setSaving] = React.useState(false);
  const [tab, setTab] = React.useState<"config" | "models">("config");
  const [editingModel, setEditingModel] = React.useState<{
    index: number; // -1 表示新增
    model: ProviderModel;
  } | null>(null);
  const [fetching, setFetching] = React.useState(false);

  // 无未保存修改时跟随服务端快照
  React.useEffect(() => {
    if (!dirty && stored) setDraft(stored);
  }, [stored, dirty]);

  const swipe = useSwipeTabs({
    count: 2,
    active: tab === "config" ? 0 : 1,
    onSwipe: (next) => setTab(next === 0 ? "config" : "models"),
  });

  if (!providerId) return <Navigate to="/settings/providers" replace />;
  if (settings && !stored) return <Navigate to="/settings/providers" replace />;
  if (!draft) return null;

  const patch = (fields: Partial<ProviderProfile>) => {
    setDraft((current) => (current ? { ...current, ...fields } : current));
    setDirty(true);
  };

  const patchModels = (models: ProviderModel[]) => patch({ models });

  const handleFetchModels = async () => {
    setFetching(true);
    try {
      const result = await api.post<{ models: ProviderModel[] }>("settings/provider/models", draft);
      patchModels(result.models ?? []);
      toast.success(t("settings_page.models_loaded", { count: (result.models ?? []).length }));
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.load_models_failed")));
    } finally {
      setFetching(false);
    }
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      await api.post("settings/provider", draft);
      setDirty(false);
      toast.success(t("settings_page.saved"));
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    if (
      !(await confirmDialog({
        title: t("settings_page.delete_provider_confirm", { name: draft.name }),
        destructive: true,
      }))
    ) {
      return;
    }
    try {
      await api.post("settings/provider/delete", { providerId: draft.id });
      toast.success(t("settings_page.saved"));
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  const models = draft.models ?? [];
  const customHeaders =
    (draft.customHeaders as { name: string; value: string }[] | undefined) ?? [];

  return (
    <div className="mx-auto min-h-svh w-full max-w-5xl px-10 py-8 pb-24">
      <div className="mb-2 flex items-center gap-2">
        <Button variant="ghost" size="icon-sm" asChild aria-label={t("settings_page.back")}>
          <Link to="/settings/providers">
            <ArrowLeft className="size-4" />
          </Link>
        </Button>
        <h1 className="truncate text-xl font-semibold">
          {draft.name || t("settings_page.edit_provider")}
        </h1>
      </div>

      {!mirror && (
        <div className="mb-4 mx-auto max-w-3xl flex gap-1 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
          {(["config", "models"] as const).map((tabId) => (
            <button
              key={tabId}
              type="button"
              className={
                "relative shrink-0 whitespace-nowrap px-3 py-2 text-sm transition-colors " +
                (tab === tabId ? "text-foreground" : "text-muted-foreground hover:text-foreground")
              }
              onClick={() => setTab(tabId)}
            >
              {t(`settings_page.provider_tab_${tabId}`)}
              {tab === tabId && (
                <motion.span
                  layoutId="tab-underline-provider"
                  className="absolute inset-x-1 bottom-0 h-[2px] rounded-full bg-primary"
                  transition={{ type: "spring", stiffness: 550, damping: 42 }}
                />
              )}
            </button>
          ))}
        </div>
      )}

      {mirror ? (
        <StationMirrorView
          name={draft.name}
          baseUrl={String(draft.baseUrl ?? "")}
          models={models}
        />
      ) : (
        <SwipeTrack swipe={swipe}>
          <div className="mx-auto max-w-3xl space-y-1">
            <div className="flex items-center justify-between gap-4 px-4 py-3">
              <div className="text-sm">{t("settings_page.enabled")}</div>
              <SwitchRowInline checked={draft.enabled} onToggle={(v) => patch({ enabled: v })} />
            </div>
            <LabeledField label={t("settings_page.name")}>
              <Input value={draft.name} onChange={(e) => patch({ name: e.target.value })} />
            </LabeledField>
            <LabeledField label={t("settings_page.base_url")}>
              <Input
                value={String(draft.baseUrl ?? "")}
                onChange={(e) => patch({ baseUrl: e.target.value } as Partial<ProviderProfile>)}
                placeholder="https://api.example.com/v1"
              />
            </LabeledField>
            <LabeledField label={t("settings_page.api_key")}>
              <Input
                type="password"
                value={String(draft.apiKey ?? "")}
                onChange={(e) => patch({ apiKey: e.target.value } as Partial<ProviderProfile>)}
                placeholder={t("settings_page.api_key_placeholder")}
              />
            </LabeledField>
            <div className="px-4 py-3">
              <div className="mb-2 flex items-center justify-between">
                <span className="text-sm text-muted-foreground">
                  {t("settings_page.custom_headers")} · {customHeaders.length}
                </span>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() =>
                    patch({
                      customHeaders: [...customHeaders, { name: "", value: "" }],
                    } as Partial<ProviderProfile>)
                  }
                >
                  <Plus className="size-4" />
                  {t("settings_page.add")}
                </Button>
              </div>
              {customHeaders.map((header, index) => (
                <div key={index} className="mb-2 flex items-center gap-2">
                  <Input
                    className="flex-1"
                    placeholder="Authorization"
                    defaultValue={header.name}
                    onBlur={(e) =>
                      patch({
                        customHeaders: customHeaders.map((h, i) =>
                          i === index ? { ...h, name: e.target.value } : h,
                        ),
                      } as Partial<ProviderProfile>)
                    }
                  />
                  <Input
                    className="flex-1"
                    placeholder="Bearer {{apiKey}}"
                    defaultValue={header.value}
                    onBlur={(e) =>
                      patch({
                        customHeaders: customHeaders.map((h, i) =>
                          i === index ? { ...h, value: e.target.value } : h,
                        ),
                      } as Partial<ProviderProfile>)
                    }
                  />
                  <Button
                    variant="ghost"
                    size="icon"
                    className="text-destructive"
                    onClick={() =>
                      patch({
                        customHeaders: customHeaders.filter((_, i) => i !== index),
                      } as Partial<ProviderProfile>)
                    }
                  >
                    <Trash2 className="size-4" />
                  </Button>
                </div>
              ))}
            </div>
          </div>

          <div className="mx-auto max-w-3xl space-y-1">
            <div className="flex items-center justify-between px-4 py-3">
              <span className="text-sm text-muted-foreground">
                {t("settings_page.models")} · {models.length}
              </span>
              <div className="flex gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => void handleFetchModels()}
                  disabled={fetching}
                >
                  {fetching ? (
                    <Loader2 className="size-4 animate-spin" />
                  ) : (
                    <RefreshCw className="size-4" />
                  )}
                  {t("settings_page.load_models")}
                </Button>
                <Button
                  size="sm"
                  onClick={() =>
                    setEditingModel({
                      index: -1,
                      model: {
                        id: newId(),
                        modelId: "",
                        displayName: "",
                        type: "CHAT",
                        inputModalities: ["TEXT"],
                        outputModalities: ["TEXT"],
                        abilities: [],
                      },
                    })
                  }
                >
                  <Plus className="size-4" />
                  {t("settings_page.add")}
                </Button>
              </div>
            </div>
            {models.length === 0 && (
              <div className="px-4 py-3 text-sm text-muted-foreground">
                {t("settings_page.no_models")}
              </div>
            )}
            {models.map((model, index) => (
              <div
                key={model.id}
                className="flex cursor-pointer items-center gap-3 rounded-card px-4 py-2.5 hover:bg-accent/50"
                onClick={() => setEditingModel({ index, model })}
              >
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm">{model.displayName || model.modelId}</div>
                  <div className="truncate text-xs text-muted-foreground">{model.modelId}</div>
                </div>
                <span className="text-xs text-muted-foreground">{model.type}</span>
                <Button
                  variant="ghost"
                  size="icon"
                  className="text-destructive"
                  onClick={(event) => {
                    event.stopPropagation();
                    patchModels(models.filter((_, i) => i !== index));
                  }}
                >
                  <Trash2 className="size-4" />
                </Button>
              </div>
            ))}
          </div>
        </SwipeTrack>
      )}

      {/* 底部保存条（电台镜像隐藏） */}
      {!mirror && (
        <div className="fixed inset-x-0 bottom-0 flex justify-center pb-6">
          <div className="flex items-center gap-2 rounded-2xl border border-border bg-background/95 px-3 py-2 shadow-lg backdrop-blur">
            <Button
              variant="ghost"
              size="sm"
              className="text-destructive"
              onClick={() => void handleDelete()}
            >
              <Trash2 className="size-4" />
            </Button>
            <Button size="sm" onClick={() => void handleSave()} disabled={saving || !dirty}>
              {saving ? <Loader2 className="size-4 animate-spin" /> : null}
              {t("settings_page.save")}
            </Button>
          </div>
        </div>
      )}

      {!mirror && editingModel && (
        <ModelEditDialog
          model={editingModel.model}
          isNew={editingModel.index === -1}
          onClose={() => setEditingModel(null)}
          onSave={(model) => {
            if (editingModel.index === -1) {
              patchModels([...models, model]);
            } else {
              patchModels(models.map((m, i) => (i === editingModel.index ? model : m)));
            }
            setEditingModel(null);
          }}
        />
      )}
    </div>
  );
}

function SwitchRowInline({
  checked,
  onToggle,
}: {
  checked: boolean;
  onToggle: (v: boolean) => void;
}) {
  return <Switch checked={checked} onCheckedChange={onToggle} />;
}

function LabeledField({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="px-4 py-3">
      <div className="mb-1.5 text-sm text-muted-foreground">{label}</div>
      {children}
    </div>
  );
}

/** S4 电台镜像 provider 的只读视图（无编辑控件） */
function StationMirrorView(props: { name: string; baseUrl: string; models: ProviderModel[] }) {
  const { t } = useTranslation();
  return (
    <div className="mx-auto max-w-3xl space-y-3">
      <div className="rounded-xl border border-border bg-muted/40 px-4 py-3 text-sm text-muted-foreground">
        {t("settings_page.station_readonly")}
      </div>
      <div className="px-4 text-sm">
        <span className="text-muted-foreground">{t("settings_page.name")}：</span>
        {props.name}
      </div>
      <div className="px-4 text-sm">
        <span className="text-muted-foreground">{t("settings_page.base_url")}：</span>
        {props.baseUrl || "-"}
      </div>
      <div className="space-y-1">
        {props.models.map((model) => (
          <div key={model.id} className="flex items-center gap-3 rounded-card px-4 py-2.5">
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm">{model.displayName || model.modelId}</div>
              <div className="truncate text-xs text-muted-foreground">{model.modelId}</div>
            </div>
            <span className="text-xs text-muted-foreground">{model.type}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function ModelEditDialog({
  model,
  isNew,
  onClose,
  onSave,
}: {
  model: ProviderModel;
  isNew: boolean;
  onClose: () => void;
  onSave: (model: ProviderModel) => void;
}) {
  const { t } = useTranslation();
  const [draft, setDraft] = React.useState<ProviderModel>(model);

  const patch = (fields: Partial<ProviderModel>) =>
    setDraft((current) => ({ ...current, ...fields }));

  const toggleValue = <T,>(list: T[], value: T): T[] =>
    list.includes(value) ? list.filter((x) => x !== value) : [...list, value];

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[85svh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>
            {isNew ? t("settings_page.add_model") : t("settings_page.edit_model")}
          </DialogTitle>
        </DialogHeader>
        <div className="space-y-4">
          <LabeledField label={t("settings_page.model_id")}>
            <Input value={draft.modelId} onChange={(e) => patch({ modelId: e.target.value })} />
          </LabeledField>
          <LabeledField label={t("settings_page.display_name")}>
            <Input
              value={draft.displayName}
              onChange={(e) => patch({ displayName: e.target.value })}
              placeholder={draft.modelId}
            />
          </LabeledField>
          <LabeledField label={t("settings_page.model_type")}>
            <Select
              value={draft.type}
              onValueChange={(value) => patch({ type: value as ProviderModel["type"] })}
            >
              <SelectTrigger className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {(["CHAT", "IMAGE", "EMBEDDING"] as const).map((type) => (
                  <SelectItem key={type} value={type}>
                    {type}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </LabeledField>
          <LabeledField label={t("settings_page.input_modalities")}>
            <ChipGroup
              options={["TEXT", "IMAGE"]}
              selected={(draft.inputModalities as string[] | undefined) ?? []}
              onToggle={(value) =>
                patch({
                  inputModalities: toggleValue((draft.inputModalities as string[]) ?? [], value),
                } as Partial<ProviderModel>)
              }
            />
          </LabeledField>
          <LabeledField label={t("settings_page.output_modalities")}>
            <ChipGroup
              options={["TEXT", "IMAGE"]}
              selected={(draft.outputModalities as string[] | undefined) ?? []}
              onToggle={(value) =>
                patch({
                  outputModalities: toggleValue((draft.outputModalities as string[]) ?? [], value),
                } as Partial<ProviderModel>)
              }
            />
          </LabeledField>
          <LabeledField label={t("settings_page.abilities")}>
            <ChipGroup
              options={["TOOL", "REASONING"]}
              selected={(draft.abilities as string[] | undefined) ?? []}
              onToggle={(value) =>
                patch({
                  abilities: toggleValue((draft.abilities as string[]) ?? [], value),
                } as Partial<ProviderModel>)
              }
            />
          </LabeledField>
          <LabeledField label={t("settings_page.context_length")}>
            <div className="flex flex-wrap items-center gap-2">
              {[
                { label: "128k", value: 128_000 },
                { label: "200k", value: 200_000 },
                { label: "1M", value: 1_000_000 },
              ].map((preset) => (
                <Button
                  key={preset.value}
                  variant={draft.contextLength === preset.value ? "default" : "outline"}
                  size="sm"
                  onClick={() => patch({ contextLength: preset.value } as Partial<ProviderModel>)}
                >
                  {preset.label}
                </Button>
              ))}
              <Input
                type="number"
                className="w-32"
                placeholder={t("settings_page.custom")}
                value={
                  ![128_000, 200_000, 1_000_000].includes(Number(draft.contextLength)) &&
                  draft.contextLength
                    ? String(draft.contextLength)
                    : ""
                }
                onChange={(e) =>
                  patch({
                    contextLength: e.target.value ? Number(e.target.value) : undefined,
                  } as Partial<ProviderModel>)
                }
              />
            </div>
          </LabeledField>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("settings_page.cancel")}
          </Button>
          <Button onClick={() => onSave(draft)} disabled={!draft.modelId.trim()}>
            {t("settings_page.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function ChipGroup({
  options,
  selected,
  onToggle,
}: {
  options: readonly string[];
  selected: string[];
  onToggle: (value: string) => void;
}) {
  return (
    <div className="flex flex-wrap gap-2">
      {options.map((option) => {
        const isSelected = selected.includes(option);
        return (
          <button
            key={option}
            type="button"
            className={
              "rounded-full px-3 py-1 text-xs transition-colors " +
              (isSelected
                ? "bg-accent text-foreground"
                : "text-muted-foreground hover:bg-accent/50")
            }
            onClick={() => onToggle(option)}
          >
            {option}
          </button>
        );
      })}
    </div>
  );
}
