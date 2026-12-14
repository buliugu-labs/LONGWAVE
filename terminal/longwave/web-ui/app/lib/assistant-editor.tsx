import * as React from "react";

import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { Switch } from "~/components/ui/switch";
import api, { ApiError } from "~/services/api";
import { useSettingsStore } from "~/stores";
import type { AssistantAvatar, AssistantProfile } from "~/types";

/** 助手头像的持久化形状（kotlinx 多态默认全限定名判别，兼容短名） */
const AVATAR_EMOJI_TYPE = "me.rerere.rikkahub.data.model.Avatar.Emoji";
const AVATAR_DUMMY_TYPE = "me.rerere.rikkahub.data.model.Avatar.Dummy";

export const AVATAR_DUMMY: AssistantAvatar = { type: AVATAR_DUMMY_TYPE };

export function avatarToEmojiInput(raw: unknown): string {
  if (typeof raw === "object" && raw !== null) {
    const obj = raw as AssistantAvatar;
    const type = String(obj.type ?? "");
    if ((type === AVATAR_EMOJI_TYPE || type === "emoji") && typeof obj.content === "string") {
      return obj.content;
    }
  }
  return "";
}

/** 空串 → Dummy，否则 Emoji 头像 */
export function emojiInputToAvatar(emoji: string): AssistantAvatar {
  const trimmed = emoji.trim();
  if (!trimmed) return AVATAR_DUMMY;
  return { type: AVATAR_EMOJI_TYPE, content: trimmed };
}

/**
 * 助手草稿编辑器：字段改动先进本地 draft，文本类失焦（commit）才整份
 * POST /settings/assistant/save 落库；开关/下拉即时提交。
 * 保存后 SSE 推回新 settings，dirty=false 时 draft 跟随 store。
 */
export function useAssistantEditor(id: string | undefined) {
  const settings = useSettingsStore((state) => state.settings);
  const stored = React.useMemo(
    () => settings?.assistants.find((assistant) => assistant.id === id) ?? null,
    [id, settings],
  );

  const [draft, setDraft] = React.useState<AssistantProfile | null>(stored);
  const [dirty, setDirty] = React.useState(false);
  const draftRef = React.useRef(draft);
  draftRef.current = draft;

  React.useEffect(() => {
    if (!dirty && stored) {
      setDraft(stored);
    }
  }, [dirty, stored]);

  const persist = React.useCallback(async (next: AssistantProfile) => {
    try {
      await api.post("settings/assistant/save", next);
    } catch (error) {
      toast.error(error instanceof ApiError ? error.message : String(error));
    }
  }, []);

  /** 改字段但不落库（文本输入用，失焦调 commit） */
  const patch = React.useCallback((fields: Partial<AssistantProfile>) => {
    setDraft((current) => {
      if (!current) return current;
      setDirty(true);
      return { ...current, ...fields };
    });
  }, []);

  /** 改字段并立即落库（开关/下拉/列表编辑用） */
  const patchAndSave = React.useCallback(
    (fields: Partial<AssistantProfile>) => {
      const current = draftRef.current;
      if (!current) return;
      const next = { ...current, ...fields };
      setDraft(next);
      setDirty(false);
      void persist(next);
    },
    [persist],
  );

  /** 把本地草稿整份落库 */
  const commit = React.useCallback(() => {
    if (!dirty) return;
    const current = draftRef.current;
    if (current) {
      setDirty(false);
      void persist(current);
    }
  }, [dirty, persist]);

  return {
    assistant: draft,
    dirty,
    patch,
    patchAndSave,
    commit,
    notFound: Boolean(settings) && !stored,
  };
}

export type AssistantEditorApi = ReturnType<typeof useAssistantEditor>;

/** 本地工具的序列化形状：LocalToolOption 各子类是 @Serializable object，SerialName 字符串 */
export function readStringList(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .map((item) => {
      if (typeof item === "string") return item;
      if (typeof item === "object" && item !== null) {
        const obj = item as Record<string, unknown>;
        if (typeof obj.type === "string") return obj.type;
        if (typeof obj.name === "string") return obj.name;
      }
      return null;
    })
    .filter((item): item is string => Boolean(item));
}

// ---------- 表单原子组件 ----------

export function SettingRow({
  label,
  description,
  control,
}: {
  label: React.ReactNode;
  description?: string;
  control?: React.ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-4 px-4 py-3">
      <div className="min-w-0">
        <div className="text-sm">{label}</div>
        {description && <div className="mt-0.5 text-xs text-muted-foreground">{description}</div>}
      </div>
      {control && <div className="shrink-0">{control}</div>}
    </div>
  );
}

export function SwitchRow({
  label,
  description,
  checked,
  disabled = false,
  onCheckedChange,
}: {
  label: string;
  description?: string;
  checked: boolean;
  disabled?: boolean;
  onCheckedChange: (checked: boolean) => void;
}) {
  return (
    <SettingRow
      label={label}
      description={description}
      control={<Switch checked={checked} disabled={disabled} onCheckedChange={onCheckedChange} />}
    />
  );
}

export function TextFieldRow({
  label,
  value,
  placeholder,
  onDraftChange,
  onCommit,
}: {
  label: string;
  value: string;
  placeholder?: string;
  onDraftChange: (value: string) => void;
  onCommit: () => void;
}) {
  return (
    <div className="px-4 py-3">
      <span className="mb-1.5 block text-sm">{label}</span>
      <input
        className="h-9 w-full rounded-none border-b border-[color:var(--lw-input-line)] bg-transparent px-3 text-sm outline-none hover:border-input focus-visible:border-primary"
        value={value}
        placeholder={placeholder}
        onChange={(event) => onDraftChange(event.target.value)}
        onBlur={onCommit}
      />
    </div>
  );
}

export function TextAreaRow({
  label,
  value,
  placeholder,
  rows = 6,
  onDraftChange,
  onCommit,
}: {
  label: string;
  value: string;
  placeholder?: string;
  rows?: number;
  onDraftChange: (value: string) => void;
  onCommit: () => void;
}) {
  return (
    <div className="px-4 py-3">
      <span className="mb-1.5 block text-sm">{label}</span>
      <textarea
        className="w-full rounded-none border-b border-[color:var(--lw-input-line)] bg-transparent px-3 py-2 text-sm outline-none hover:border-input focus-visible:border-primary"
        rows={rows}
        value={value}
        placeholder={placeholder}
        onChange={(event) => onDraftChange(event.target.value)}
        onBlur={onCommit}
      />
    </div>
  );
}

/** 可选数字：空串=undefined/null；失焦解析后交给 onSave 落库 */
export function NumberFieldRow({
  label,
  description,
  value,
  placeholder,
  min,
  onSave,
}: {
  label: string;
  description?: string;
  value: number | null | undefined;
  placeholder?: string;
  min?: number;
  onSave: (value: number | null) => void;
}) {
  const { t } = useTranslation();
  const editingRef = React.useRef(false);
  const [local, setLocal] = React.useState(() => value?.toString() ?? "");

  React.useEffect(() => {
    if (!editingRef.current) setLocal(value?.toString() ?? "");
  }, [value]);

  const commit = () => {
    editingRef.current = false;
    const trimmed = local.trim();
    if (trimmed === "") {
      onSave(null);
      return;
    }
    const num = Number(trimmed);
    if (Number.isNaN(num) || (min !== undefined && num < min)) {
      toast.error(t("settings_page.invalid_number"));
      setLocal(value?.toString() ?? "");
      return;
    }
    onSave(num);
  };

  return (
    <div className="flex items-center justify-between gap-4 px-4 py-3">
      <div className="min-w-0">
        <div className="text-sm">{label}</div>
        {description && <div className="mt-0.5 text-xs text-muted-foreground">{description}</div>}
      </div>
      <input
        type="number"
        min={min}
        className="h-9 w-28 rounded-none border-b border-[color:var(--lw-input-line)] bg-transparent px-3 text-sm outline-none hover:border-input focus-visible:border-primary"
        value={local}
        placeholder={placeholder}
        onChange={(event) => {
          editingRef.current = true;
          setLocal(event.target.value);
        }}
        onBlur={commit}
      />
    </div>
  );
}
