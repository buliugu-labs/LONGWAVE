import * as React from "react";
import { useNavigate } from "react-router";

import { Plus, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { SettingsPageShell } from "~/components/settings/menu";
import { AIIcon } from "~/components/ui/ai-icon";
import { Badge } from "~/components/ui/badge";
import { Button } from "~/components/ui/button";
import { Switch } from "~/components/ui/switch";
import { patchErrorMessage } from "~/lib/settings-patch";
import { useTerminalModeGuard } from "~/lib/terminal-mode";
import { confirmDialog } from "~/components/dialog-service";
import api from "~/services/api";
import { useSettingsStore } from "~/stores";
import type { ProviderProfile } from "~/types";

function newId(): string {
  return crypto.randomUUID();
}

const PROVIDER_TEMPLATES: Array<{ type: string; name: string; baseUrl: string }> = [
  { type: "openai", name: "OpenAI", baseUrl: "https://api.openai.com/v1" },
  { type: "google", name: "Google", baseUrl: "https://generativelanguage.googleapis.com" },
  { type: "claude", name: "Claude", baseUrl: "https://api.anthropic.com" },
  // 本地 OpenAI 兼容软件（longwave 运行时只走 openai 协议，见 lw-core request.rs openai_config）：
  // Ollama 忽略鉴权（apiKey 可留空或填 ollama）；LM Studio 默认端口 1234；
  // Unsloth Desktop/Studio 默认 8888，key 在 App 内 Settings→API 生成；
  // Strata 默认 8080（`strata launch` 会打印实际地址），localhost 默认可免 key。
  { type: "openai", name: "Ollama", baseUrl: "http://localhost:11434/v1" },
  { type: "openai", name: "LM Studio", baseUrl: "http://localhost:1234/v1" },
  { type: "openai", name: "Unsloth", baseUrl: "http://localhost:8888/v1" },
  { type: "openai", name: "Strata", baseUrl: "http://127.0.0.1:8080/v1" },
];

export default function SettingsProvidersPage() {
  // 终端模式下模型页暂且停用：直达/残留导航重定向回设置宫格
  useTerminalModeGuard();
  const { t } = useTranslation();
  const navigate = useNavigate();
  const settings = useSettingsStore((state) => state.settings);
  const [addOpen, setAddOpen] = React.useState(false);

  if (!settings) return null;

  const openAddDialog = () => setAddOpen(true);

  const handleToggle = async (provider: ProviderProfile, enabled: boolean) => {
    try {
      await api.post("settings/provider/toggle", { providerId: provider.id, enabled });
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  const handleDelete = async (provider: ProviderProfile) => {
    if (
      !(await confirmDialog({
        title: t("settings_page.delete_provider_confirm", { name: provider.name }),
        destructive: true,
      }))
    ) {
      return;
    }
    try {
      await api.post("settings/provider/delete", { providerId: provider.id });
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  return (
    <SettingsPageShell title={t("settings_page.providers")}>
      <div className="flex justify-end">
        <Button size="sm" onClick={openAddDialog}>
          <Plus className="size-4" />
          {t("settings_page.add_provider")}
        </Button>
      </div>
      <div className="space-y-2">
        {settings.providers.map((provider) => (
          <div
            key={provider.id}
            className="flex cursor-pointer items-center gap-3 rounded-card p-3 transition-colors hover:bg-accent/50"
            onClick={() => navigate(`/settings/providers/${provider.id}`)}
          >
            <AIIcon name={provider.name} size={32} />
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <span className="truncate text-sm font-medium">{provider.name}</span>
                <Badge variant="secondary" className="shrink-0">
                  {String(provider.type ?? "provider")}
                </Badge>
                {!provider.enabled && (
                  <Badge variant="outline" className="shrink-0">
                    {t("settings_page.disabled")}
                  </Badge>
                )}
                {provider.lwStation && (
                  <Badge variant="secondary" className="shrink-0">
                    {t("settings_page.station_mirror")}
                  </Badge>
                )}
              </div>
              <div className="mt-0.5 truncate text-xs text-muted-foreground">
                {String(provider.baseUrl ?? "")} · {provider.models?.length ?? 0}{" "}
                {t("settings_page.models_count")}
              </div>
            </div>
            {!provider.lwStation && (
              <Switch
                checked={provider.enabled}
                onCheckedChange={(checked) => void handleToggle(provider, checked)}
                onClick={(event) => event.stopPropagation()}
              />
            )}
            {!provider.lwStation && (
              <Button
                variant="ghost"
                size="icon"
                className="text-destructive"
                onClick={(event) => {
                  event.stopPropagation();
                  void handleDelete(provider);
                }}
                aria-label={t("settings_page.delete")}
              >
                <Trash2 className="size-4" />
              </Button>
            )}
          </div>
        ))}
      </div>
      <AddProviderDialog open={addOpen} onOpenChange={setAddOpen} />
    </SettingsPageShell>
  );
}

/** 新建提供商：选类型 -> 建默认配置并落库 -> 直接进详情页编辑 */
function AddProviderDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();

  const handlePick = async (template: (typeof PROVIDER_TEMPLATES)[number]) => {
    const provider = {
      type: template.type,
      id: newId(),
      enabled: true,
      name: template.name,
      apiKey: "",
      baseUrl: template.baseUrl,
      models: [],
    };
    try {
      await api.post("settings/provider", provider);
      onOpenChange(false);
      navigate(`/settings/providers/${provider.id}`);
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  return (
    <div
      className={
        open ? "fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4" : "hidden"
      }
      onClick={() => onOpenChange(false)}
    >
      {open && (
        <div
          className="w-full max-w-md rounded-2xl border border-border bg-background p-4 shadow-xl"
          onClick={(event) => event.stopPropagation()}
        >
          <div className="mb-3 text-base font-medium">
            {t("settings_page.select_provider_type")}
          </div>
          <div className="space-y-2">
            {PROVIDER_TEMPLATES.map((template) => (
              <button
                key={template.name}
                type="button"
                className="flex w-full items-center gap-3 rounded-card px-3 py-2.5 text-left hover:bg-accent/50"
                onClick={() => void handlePick(template)}
              >
                <AIIcon name={template.name} size={28} />
                <div>
                  <div className="text-sm font-medium">{template.name}</div>
                  <div className="text-xs text-muted-foreground">{template.baseUrl}</div>
                </div>
              </button>
            ))}
          </div>
          <div className="mt-3 flex justify-end">
            <Button variant="ghost" size="sm" onClick={() => onOpenChange(false)}>
              {t("settings_page.cancel")}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
