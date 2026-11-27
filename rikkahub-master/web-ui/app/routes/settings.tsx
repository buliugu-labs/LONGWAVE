import * as React from "react";
import { useNavigate } from "react-router";

import {
  ArrowLeft,
  Loader2,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { AIIcon } from "~/components/ui/ai-icon";
import { Badge } from "~/components/ui/badge";
import { Button } from "~/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";
import { Input } from "~/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "~/components/ui/select";
import { Switch } from "~/components/ui/switch";
import { Textarea } from "~/components/ui/textarea";
import api, { ApiError } from "~/services/api";
import { useSettingsStore } from "~/stores";
import type { AssistantProfile, ProviderModel, ProviderProfile } from "~/types";

export function meta() {
  return [{ title: "RikkaHub Settings" }];
}

type ProviderType = "openai" | "google" | "claude";

const PROVIDER_TYPES: ProviderType[] = ["openai", "google", "claude"];

const DEFAULT_BASE_URLS: Record<ProviderType, string> = {
  openai: "https://api.openai.com/v1",
  google: "https://generativelanguage.googleapis.com",
  claude: "https://api.anthropic.com",
};

interface ChatModelOption {
  id: string;
  label: string;
  providerName: string;
}

function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof ApiError) {
    return error.message;
  }
  return fallback;
}

function newId(): string {
  return crypto.randomUUID();
}

export default function SettingsPage() {
  const navigate = useNavigate();
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);

  const chatModels: ChatModelOption[] = React.useMemo(() => {
    if (!settings) return [];
    return settings.providers.flatMap((provider) =>
      (provider.models ?? [])
        .filter((model) => model.type === "CHAT")
        .map((model) => ({
          id: model.id,
          label: model.displayName || model.modelId,
          providerName: provider.name,
        })),
    );
  }, [settings]);

  if (!settings) {
    return (
      <div className="flex min-h-svh items-center justify-center text-muted-foreground">
        <Loader2 className="size-5 animate-spin" />
      </div>
    );
  }

  return (
    <div className="mx-auto min-h-svh w-full max-w-3xl px-4 py-6">
      <div className="mb-6 flex items-center gap-2">
        <Button
          variant="ghost"
          size="icon"
          onClick={() => navigate("/")}
          aria-label={t("settings_page.back")}
        >
          <ArrowLeft className="size-4" />
        </Button>
        <h1 className="text-xl font-semibold">{t("settings_page.title")}</h1>
      </div>

      <div className="space-y-8">
        <DefaultModelsSection settings={settings} chatModels={chatModels} />
        <ProvidersSection settings={settings} />
        <AssistantsSection settings={settings} chatModels={chatModels} />
      </div>
    </div>
  );
}

// ---------- 全局默认模型 ----------

function DefaultModelsSection({
  settings,
  chatModels,
}: {
  settings: NonNullable<ReturnType<typeof useSettingsStore.getState>["settings"]>;
  chatModels: ChatModelOption[];
}) {
  const { t } = useTranslation();
  return (
    <section className="space-y-3">
      <h2 className="text-base font-medium">{t("settings_page.default_models")}</h2>
      <div className="space-y-4 rounded-xl border p-4">
        <div className="space-y-2">
          <span className="text-sm text-muted-foreground">{t("settings_page.chat_model")}</span>
          <ModelSelect
            value={settings.chatModelId}
            models={chatModels}
            onSelect={(modelId) => api.post("settings/model/chat", { modelId })}
          />
        </div>
        <div className="space-y-2">
          <span className="text-sm text-muted-foreground">{t("settings_page.fast_model")}</span>
          <ModelSelect
            value={settings.fastModelId as string | undefined}
            models={chatModels}
            onSelect={(modelId) => api.post("settings/model/fast", { modelId })}
          />
        </div>
      </div>
    </section>
  );
}

function ModelSelect({
  value,
  models,
  onSelect,
}: {
  value?: string;
  models: ChatModelOption[];
  onSelect: (modelId: string) => Promise<unknown>;
}) {
  const { t } = useTranslation();
  const [pending, setPending] = React.useState(false);
  const selected = models.find((model) => model.id === value);

  return (
    <Select
      value={value ?? undefined}
      onValueChange={async (modelId) => {
        setPending(true);
        try {
          await onSelect(modelId);
        } catch (error) {
          toast.error(errorMessage(error, t("settings_page.save_failed")));
        } finally {
          setPending(false);
        }
      }}
    >
      <SelectTrigger className="w-full">
        <SelectValue placeholder={t("settings_page.select_model")}>
          {selected ? `${selected.label} (${selected.providerName})` : undefined}
        </SelectValue>
      </SelectTrigger>
      <SelectContent>
        {models.map((model) => (
          <SelectItem key={model.id} value={model.id}>
            {model.label} ({model.providerName})
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

// ---------- 提供商 ----------

function ProvidersSection({
  settings,
}: {
  settings: NonNullable<ReturnType<typeof useSettingsStore.getState>["settings"]>;
}) {
  const { t } = useTranslation();
  const [dialogOpen, setDialogOpen] = React.useState(false);
  const [editing, setEditing] = React.useState<ProviderProfile | null>(null);

  const openCreate = () => {
    setEditing(null);
    setDialogOpen(true);
  };
  const openEdit = (provider: ProviderProfile) => {
    setEditing(provider);
    setDialogOpen(true);
  };

  const handleToggle = async (provider: ProviderProfile, enabled: boolean) => {
    try {
      await api.post("settings/provider/toggle", { providerId: provider.id, enabled });
    } catch (error) {
      toast.error(errorMessage(error, t("settings_page.save_failed")));
    }
  };

  const handleDelete = async (provider: ProviderProfile) => {
    if (!window.confirm(t("settings_page.delete_provider_confirm", { name: provider.name }))) {
      return;
    }
    try {
      await api.post("settings/provider/delete", { providerId: provider.id });
    } catch (error) {
      toast.error(errorMessage(error, t("settings_page.save_failed")));
    }
  };

  return (
    <section className="space-y-3">
      <div className="flex items-center justify-between">
        <h2 className="text-base font-medium">{t("settings_page.providers")}</h2>
        <Button size="sm" onClick={openCreate}>
          <Plus className="size-4" />
          {t("settings_page.add_provider")}
        </Button>
      </div>
      <div className="space-y-2">
        {settings.providers.map((provider) => (
          <div key={provider.id} className="flex items-center gap-3 rounded-xl border p-3">
            <AIIcon name={provider.name} size={32} />
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <span className="truncate text-sm font-medium">{provider.name}</span>
                <Badge variant="secondary" className="shrink-0">
                  {String(provider.type ?? "provider")}
                </Badge>
              </div>
              <div className="mt-0.5 truncate text-xs text-muted-foreground">
                {String(provider.baseUrl ?? "")} · {provider.models?.length ?? 0}{" "}
                {t("settings_page.models_count")}
              </div>
            </div>
            <Switch
              checked={provider.enabled}
              onCheckedChange={(checked) => void handleToggle(provider, checked)}
            />
            <Button
              variant="ghost"
              size="icon"
              onClick={() => openEdit(provider)}
              aria-label={t("settings_page.edit")}
            >
              <Pencil className="size-4" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              className="text-destructive"
              onClick={() => void handleDelete(provider)}
              aria-label={t("settings_page.delete")}
            >
              <Trash2 className="size-4" />
            </Button>
          </div>
        ))}
      </div>
      <ProviderDialog
        open={dialogOpen}
        onOpenChange={setDialogOpen}
        initial={editing}
      />
    </section>
  );
}

function ProviderDialog({
  open,
  onOpenChange,
  initial,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  initial: ProviderProfile | null;
}) {
  const { t } = useTranslation();
  // 保留原对象上的未知字段（quotaQuery/chatCompletionsPath 等），只改表单里的
  const [draft, setDraft] = React.useState<ProviderProfile | null>(null);
  const [models, setModels] = React.useState<ProviderModel[]>([]);
  const [loadingModels, setLoadingModels] = React.useState(false);
  const [saving, setSaving] = React.useState(false);

  React.useEffect(() => {
    if (!open) return;
    const base: ProviderProfile = initial
      ? { ...initial }
      : ({
          type: "openai",
          id: newId(),
          enabled: true,
          name: "",
          apiKey: "",
          baseUrl: DEFAULT_BASE_URLS.openai,
          models: [],
        } as ProviderProfile);
    setDraft(base);
    setModels((base.models ?? []) as ProviderModel[]);
  }, [initial, open]);

  if (!draft) return null;

  const type = (draft.type as ProviderType) ?? "openai";
  const patch = (fields: Partial<ProviderProfile>) =>
    setDraft((current) => (current ? { ...current, ...fields } : current));

  const buildJson = (): ProviderProfile => ({ ...draft, models });

  const handleFetchModels = async () => {
    setLoadingModels(true);
    try {
      const result = await api.post<{ models: ProviderModel[] }>(
        "settings/provider/models",
        buildJson(),
      );
      setModels(result.models ?? []);
      toast.success(t("settings_page.models_loaded", { count: (result.models ?? []).length }));
    } catch (error) {
      toast.error(errorMessage(error, t("settings_page.load_models_failed")));
    } finally {
      setLoadingModels(false);
    }
  };

  const handleSave = async () => {
    if (!draft.name.trim()) {
      toast.error(t("settings_page.name_required"));
      return;
    }
    setSaving(true);
    try {
      await api.post("settings/provider", buildJson());
      toast.success(t("settings_page.saved"));
      onOpenChange(false);
    } catch (error) {
      toast.error(errorMessage(error, t("settings_page.save_failed")));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[85svh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>
            {initial ? t("settings_page.edit_provider") : t("settings_page.add_provider")}
          </DialogTitle>
        </DialogHeader>
        <div className="space-y-4">
          <div className="space-y-1.5">
            <span className="text-sm text-muted-foreground">{t("settings_page.provider_type")}</span>
            <Select
              value={type}
              disabled={Boolean(initial)}
              onValueChange={(value) =>
                patch({
                  type: value,
                  baseUrl:
                    !initial || !draft.baseUrl
                      ? DEFAULT_BASE_URLS[value as ProviderType]
                      : draft.baseUrl,
                } as Partial<ProviderProfile>)
              }
            >
              <SelectTrigger className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {PROVIDER_TYPES.map((providerType) => (
                  <SelectItem key={providerType} value={providerType}>
                    {t(`settings_page.types.${providerType}`)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <div className="space-y-1.5">
            <span className="text-sm text-muted-foreground">{t("settings_page.name")}</span>
            <Input
              value={draft.name}
              onChange={(event) => patch({ name: event.target.value })}
              placeholder="My Provider"
            />
          </div>

          <div className="space-y-1.5">
            <span className="text-sm text-muted-foreground">{t("settings_page.base_url")}</span>
            <Input
              value={String(draft.baseUrl ?? "")}
              onChange={(event) => patch({ baseUrl: event.target.value } as Partial<ProviderProfile>)}
              placeholder="https://api.example.com/v1"
            />
          </div>

          <div className="space-y-1.5">
            <span className="text-sm text-muted-foreground">{t("settings_page.api_key")}</span>
            <Input
              type="password"
              value={String(draft.apiKey ?? "")}
              onChange={(event) => patch({ apiKey: event.target.value } as Partial<ProviderProfile>)}
              placeholder={t("settings_page.api_key_placeholder")}
            />
          </div>

          <div className="space-y-1.5">
            <div className="flex items-center justify-between">
              <span className="text-sm text-muted-foreground">
                {t("settings_page.models")} · {models.length}
              </span>
              <Button
                variant="outline"
                size="sm"
                onClick={() => void handleFetchModels()}
                disabled={loadingModels}
              >
                {loadingModels ? (
                  <Loader2 className="size-4 animate-spin" />
                ) : (
                  <RefreshCw className="size-4" />
                )}
                {t("settings_page.load_models")}
              </Button>
            </div>
            <div className="max-h-40 overflow-y-auto rounded-lg border p-2 text-xs text-muted-foreground">
              {models.length === 0
                ? t("settings_page.no_models")
                : models.map((model) => (
                    <div key={model.id} className="truncate py-0.5">
                      {model.displayName || model.modelId}
                    </div>
                  ))}
            </div>
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            {t("settings_page.cancel")}
          </Button>
          <Button onClick={() => void handleSave()} disabled={saving}>
            {saving ? <Loader2 className="size-4 animate-spin" /> : null}
            {t("settings_page.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

// ---------- 助手 ----------

function AssistantsSection({
  settings,
  chatModels,
}: {
  settings: NonNullable<ReturnType<typeof useSettingsStore.getState>["settings"]>;
  chatModels: ChatModelOption[];
}) {
  const { t } = useTranslation();
  const [dialogOpen, setDialogOpen] = React.useState(false);
  const [editing, setEditing] = React.useState<AssistantProfile | null>(null);

  const handleDelete = async (assistant: AssistantProfile) => {
    if (settings.assistants.length <= 1) {
      toast.error(t("settings_page.cannot_delete_last_assistant"));
      return;
    }
    if (!window.confirm(t("settings_page.delete_assistant_confirm", { name: assistant.name }))) {
      return;
    }
    try {
      await api.post("settings/assistant/delete", { assistantId: assistant.id });
    } catch (error) {
      toast.error(errorMessage(error, t("settings_page.save_failed")));
    }
  };

  return (
    <section className="space-y-3">
      <div className="flex items-center justify-between">
        <h2 className="text-base font-medium">{t("settings_page.assistants")}</h2>
        <Button
          size="sm"
          onClick={() => {
            setEditing(null);
            setDialogOpen(true);
          }}
        >
          <Plus className="size-4" />
          {t("settings_page.add_assistant")}
        </Button>
      </div>
      <div className="space-y-2">
        {settings.assistants.map((assistant) => (
          <div key={assistant.id} className="flex items-center gap-3 rounded-xl border p-3">
            <AIIcon name={assistant.name || "A"} size={32} />
            <div className="min-w-0 flex-1">
              <span className="truncate text-sm font-medium">
                {assistant.name || t("settings_page.unnamed_assistant")}
              </span>
              <div className="mt-0.5 truncate text-xs text-muted-foreground">
                {assistant.systemPrompt
                  ? String(assistant.systemPrompt).slice(0, 80)
                  : t("settings_page.no_system_prompt")}
              </div>
            </div>
            <Button
              variant="ghost"
              size="icon"
              onClick={() => {
                setEditing(assistant);
                setDialogOpen(true);
              }}
              aria-label={t("settings_page.edit")}
            >
              <Pencil className="size-4" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              className="text-destructive"
              onClick={() => void handleDelete(assistant)}
              aria-label={t("settings_page.delete")}
            >
              <Trash2 className="size-4" />
            </Button>
          </div>
        ))}
      </div>
      <AssistantDialog
        open={dialogOpen}
        onOpenChange={setDialogOpen}
        initial={editing}
        chatModels={chatModels}
      />
    </section>
  );
}

function AssistantDialog({
  open,
  onOpenChange,
  initial,
  chatModels,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  initial: AssistantProfile | null;
  chatModels: ChatModelOption[];
}) {
  const { t } = useTranslation();
  const [draft, setDraft] = React.useState<AssistantProfile | null>(null);
  const [systemPrompt, setSystemPrompt] = React.useState("");
  const [chatModelId, setChatModelId] = React.useState<string | null>(null);
  const [saving, setSaving] = React.useState(false);

  React.useEffect(() => {
    if (!open) return;
    const base: AssistantProfile = initial
      ? { ...initial }
      : {
          id: newId(),
          name: "",
          tags: [],
          systemPrompt: "",
          chatModelId: null,
        };
    setDraft(base);
    setSystemPrompt(String(base.systemPrompt ?? ""));
    setChatModelId((base.chatModelId as string | null) ?? null);
  }, [initial, open]);

  if (!draft) return null;

  const handleSave = async () => {
    setSaving(true);
    try {
      await api.post("settings/assistant/save", {
        ...draft,
        systemPrompt,
        chatModelId,
      });
      toast.success(t("settings_page.saved"));
      onOpenChange(false);
    } catch (error) {
      toast.error(errorMessage(error, t("settings_page.save_failed")));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[85svh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>
            {initial ? t("settings_page.edit_assistant") : t("settings_page.add_assistant")}
          </DialogTitle>
        </DialogHeader>
        <div className="space-y-4">
          <div className="space-y-1.5">
            <span className="text-sm text-muted-foreground">{t("settings_page.name")}</span>
            <Input
              value={draft.name}
              onChange={(event) => setDraft({ ...draft, name: event.target.value })}
              placeholder="My Assistant"
            />
          </div>

          <div className="space-y-1.5">
            <span className="text-sm text-muted-foreground">{t("settings_page.chat_model")}</span>
            <Select
              value={chatModelId ?? "__default__"}
              onValueChange={(value) => setChatModelId(value === "__default__" ? null : value)}
            >
              <SelectTrigger className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="__default__">{t("settings_page.use_global_default")}</SelectItem>
                {chatModels.map((model) => (
                  <SelectItem key={model.id} value={model.id}>
                    {model.label} ({model.providerName})
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <div className="space-y-1.5">
            <span className="text-sm text-muted-foreground">{t("settings_page.system_prompt")}</span>
            <Textarea
              value={systemPrompt}
              onChange={(event) => setSystemPrompt(event.target.value)}
              rows={8}
              className="field-sizing-fixed"
            />
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            {t("settings_page.cancel")}
          </Button>
          <Button onClick={() => void handleSave()} disabled={saving}>
            {saving ? <Loader2 className="size-4 animate-spin" /> : null}
            {t("settings_page.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
