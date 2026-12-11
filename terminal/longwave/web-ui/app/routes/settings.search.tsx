import * as React from "react";

import { ChevronDown, ChevronUp, Plus, Search, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { SettingsPageShell } from "~/components/settings/menu";
import { SwitchRow } from "~/lib/assistant-editor";
import { patchErrorMessage, patchSettings } from "~/lib/settings-patch";
import { useSettingsStore } from "~/stores";
import type { SearchServiceOption } from "~/types";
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

type FieldType = "text" | "password" | "number" | "select" | "switch" | "textarea";

interface SearchField {
  key: string;
  type: FieldType;
  options?: string[];
}

interface SearchTypeDef {
  serialName: string;
  label: string;
  fields: SearchField[];
}

const SEARCH_TYPES: SearchTypeDef[] = [
  { serialName: "bing_local", label: "Bing", fields: [] },
  { serialName: "zhipu", label: "智谱", fields: [{ key: "apiKey", type: "password" }] },
  {
    serialName: "doubao",
    label: "豆包",
    fields: [
      { key: "apiKey", type: "password" },
      { key: "mode", type: "select", options: ["global", "custom"] },
    ],
  },
  {
    serialName: "tavily",
    label: "Tavily",
    fields: [
      { key: "apiKey", type: "password" },
      { key: "depth", type: "select", options: ["basic", "advanced"] },
      { key: "includeAnswer", type: "switch" },
    ],
  },
  { serialName: "exa", label: "Exa", fields: [{ key: "apiKey", type: "password" }] },
  {
    serialName: "searxng",
    label: "SearXNG",
    fields: [
      { key: "url", type: "text" },
      { key: "engines", type: "text" },
      { key: "language", type: "text" },
      { key: "username", type: "text" },
      { key: "password", type: "password" },
    ],
  },
  {
    serialName: "linkup",
    label: "LinkUp",
    fields: [
      { key: "apiKey", type: "password" },
      { key: "depth", type: "select", options: ["standard", "deep"] },
    ],
  },
  { serialName: "brave", label: "Brave", fields: [{ key: "apiKey", type: "password" }] },
  { serialName: "metaso", label: "秘塔", fields: [{ key: "apiKey", type: "password" }] },
  { serialName: "ollama", label: "Ollama", fields: [{ key: "apiKey", type: "password" }] },
  {
    serialName: "perplexity",
    label: "Perplexity",
    fields: [
      { key: "apiKey", type: "password" },
      { key: "maxTokens", type: "number" },
      { key: "maxTokensPerPage", type: "number" },
    ],
  },
  { serialName: "firecrawl", label: "Firecrawl", fields: [{ key: "apiKey", type: "password" }] },
  {
    serialName: "jina",
    label: "Jina",
    fields: [
      { key: "apiKey", type: "password" },
      { key: "searchUrl", type: "text" },
      { key: "scrapeUrl", type: "text" },
    ],
  },
  {
    serialName: "bocha",
    label: "博查",
    fields: [
      { key: "apiKey", type: "password" },
      { key: "summary", type: "switch" },
    ],
  },
  {
    serialName: "rikkahub",
    label: "RikkaHub",
    fields: [
      { key: "apiKey", type: "password" },
      { key: "depth", type: "select", options: ["standard", "deep"] },
    ],
  },
  {
    serialName: "grok",
    label: "Grok",
    fields: [
      { key: "apiKey", type: "password" },
      { key: "model", type: "text" },
      { key: "customUrl", type: "text" },
      { key: "systemPrompt", type: "textarea" },
    ],
  },
  { serialName: "tinyfish", label: "Tinyfish", fields: [{ key: "apiKey", type: "password" }] },
  { serialName: "serper", label: "Serper", fields: [{ key: "apiKey", type: "password" }] },
  { serialName: "deepseek", label: "DeepSeek", fields: [{ key: "apiKey", type: "password" }] },
  {
    serialName: "custom_js",
    label: "Custom JS",
    fields: [
      { key: "name", type: "text" },
      { key: "searchScript", type: "textarea" },
      { key: "scrapeScript", type: "textarea" },
    ],
  },
];

function typeDefOf(option: SearchServiceOption): SearchTypeDef | undefined {
  return SEARCH_TYPES.find((def) => def.serialName === option.type);
}

export default function SettingsSearchPage() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const [editingIndex, setEditingIndex] = React.useState<number | null>(null);
  const [addOpen, setAddOpen] = React.useState(false);

  if (!settings) return null;

  const services = settings.searchServices ?? [];
  const selected = settings.searchServiceSelected ?? 0;

  const patch = async (fields: Record<string, unknown>) => {
    try {
      await patchSettings(fields);
    } catch (error) {
      toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
    }
  };

  const updateServices = (services: SearchServiceOption[]) => patch({ searchServices: services });

  const handleDelete = (index: number) => {
    const next = services.filter((_, i) => i !== index);
    void patch({
      searchServices: next,
      searchServiceSelected: Math.min(selected, Math.max(0, next.length - 1)),
    });
  };

  const handleMove = (index: number, delta: number) => {
    const target = index + delta;
    if (target < 0 || target >= services.length) return;
    const next = [...services];
    [next[index], next[target]] = [next[target], next[index]];
    // 选中项跟着移动
    let nextSelected = selected;
    if (selected === index) nextSelected = target;
    else if (selected === target) nextSelected = index;
    void patch({ searchServices: next, searchServiceSelected: nextSelected });
  };

  return (
    <SettingsPageShell title={t("settings_page.entry_search")}>
      <div className="space-y-1">
        <NumberRow
          label={t("settings_page.search_result_size")}
          value={settings.searchCommonOptions?.resultSize ?? 10}
          onSave={(value) => void patch({ searchCommonOptions: { resultSize: value } })}
        />
      </div>

      <div className="flex justify-end">
        <Button size="sm" onClick={() => setAddOpen(true)}>
          <Plus className="size-4" />
          {t("settings_page.add")}
        </Button>
      </div>

      <div className="space-y-1">
        {services.length === 0 && (
          <div className="px-4 py-3 text-sm text-muted-foreground">
            {t("settings_page.search_no_services")}
          </div>
        )}
        {services.map((service, index) => {
          const def = typeDefOf(service);
          const isSelected = index === selected;
          return (
            <div
              key={service.id}
              className={
                "flex items-center gap-3 rounded-xl px-4 py-3 transition-colors hover:bg-accent/50 " +
                (isSelected ? "bg-primary/5" : "")
              }
            >
              <button
                type="button"
                className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 text-left"
                onClick={() => void patch({ searchServiceSelected: index })}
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
                  <div className="truncate text-sm">
                    {def?.label ?? String(service.type ?? "?")}
                  </div>
                  {def && def.fields.length > 0 && (
                    <div className="truncate text-xs text-muted-foreground">
                      {Boolean(service.apiKey) || Boolean(service.url)
                        ? t("settings_page.search_configured")
                        : t("settings_page.search_not_configured")}
                    </div>
                  )}
                </div>
              </button>
              <div className="flex shrink-0 items-center">
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => handleMove(index, -1)}
                  disabled={index === 0}
                >
                  <ChevronUp className="size-4" />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => handleMove(index, 1)}
                  disabled={index === services.length - 1}
                >
                  <ChevronDown className="size-4" />
                </Button>
                <Button variant="ghost" size="icon" onClick={() => setEditingIndex(index)}>
                  <Search className="size-4" />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  className="text-destructive"
                  onClick={() => handleDelete(index)}
                >
                  <Trash2 className="size-4" />
                </Button>
              </div>
            </div>
          );
        })}
      </div>

      {editingIndex != null && services[editingIndex] && (
        <SearchServiceEditDialog
          service={services[editingIndex]}
          onClose={() => setEditingIndex(null)}
          onSave={(next) => {
            void updateServices(services.map((s, i) => (i === editingIndex ? next : s)));
            setEditingIndex(null);
          }}
        />
      )}

      {addOpen && (
        <AddServiceDialog
          onClose={() => setAddOpen(false)}
          onPick={async (def) => {
            const service: SearchServiceOption = { id: newId(), type: def.serialName };
            setAddOpen(false);
            try {
              await updateServices([...services, service]);
              setEditingIndex(services.length);
            } catch (error) {
              toast.error(patchErrorMessage(error, t("settings_page.save_failed")));
            }
          }}
        />
      )}
    </SettingsPageShell>
  );
}

function NumberRow({
  label,
  value,
  onSave,
}: {
  label: string;
  value: number;
  onSave: (value: number) => void;
}) {
  return (
    <div className="flex items-center justify-between gap-4 px-4 py-3">
      <div className="text-sm">{label}</div>
      <Input
        type="number"
        min={1}
        max={50}
        className="w-24"
        defaultValue={String(value)}
        key={value}
        onBlur={(event) => {
          const num = Number(event.target.value);
          if (!Number.isNaN(num) && num >= 1) onSave(num);
        }}
      />
    </div>
  );
}

function SearchServiceEditDialog({
  service,
  onClose,
  onSave,
}: {
  service: SearchServiceOption;
  onClose: () => void;
  onSave: (service: SearchServiceOption) => void;
}) {
  const { t } = useTranslation();
  const def = typeDefOf(service);
  const [draft, setDraft] = React.useState<SearchServiceOption>({ ...service });

  if (!def) {
    return (
      <Dialog open onOpenChange={(open) => !open && onClose()}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{String(service.type ?? "?")}</DialogTitle>
          </DialogHeader>
          <div className="text-sm text-muted-foreground">
            {t("assistant_page.ext_skills_placeholder")}
          </div>
        </DialogContent>
      </Dialog>
    );
  }

  const patch = (fields: Record<string, unknown>) =>
    setDraft((current) => ({ ...current, ...fields }));

  const labelOf = (key: string) => t(`settings_page.search_field_${key}`, key);

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[85svh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{def.label}</DialogTitle>
        </DialogHeader>
        <div className="space-y-3">
          {def.fields.map((field) => {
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
                      rows={5}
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
          {def.fields.length === 0 && (
            <div className="text-sm text-muted-foreground">
              {t("settings_page.search_no_fields")}
            </div>
          )}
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

function AddServiceDialog({
  onClose,
  onPick,
}: {
  onClose: () => void;
  onPick: (def: SearchTypeDef) => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[85svh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{t("settings_page.search_add_title")}</DialogTitle>
        </DialogHeader>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
          {SEARCH_TYPES.map((def) => (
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
