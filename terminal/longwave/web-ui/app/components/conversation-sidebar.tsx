import * as React from "react";

import dayjs from "dayjs";
import type { TFunction } from "i18next";
import { toast } from "sonner";
import {
  Check,
  Folder,
  FolderInput,
  FolderPlus,
  Laptop,
  Languages,
  Moon,
  MoreHorizontal,
  MoveRight,
  Palette,
  ArrowUp,
  Pencil,
  Pin,
  PinOff,
  Plus,
  RefreshCw,
  RotateCwSquare,
  LogOut,
  Settings2,
  Sun,
  Terminal,
  Trash2,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { useIsMobile } from "~/hooks/use-mobile";

import { InfiniteScrollArea } from "~/components/extended/infinite-scroll-area";
import { confirmDialog, promptDialog } from "~/components/dialog-service";
import { Badge } from "~/components/ui/badge";
import { Button } from "~/components/ui/button";
import { openSettingsZoom, ZOOM_BLOCK_COLOR } from "~/lib/settings-zoom";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "~/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "~/components/ui/dropdown-menu";
import { ScrollArea } from "~/components/ui/scroll-area";
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuAction,
  SidebarMenuButton,
  SidebarMenuItem,
} from "~/components/ui/sidebar";
import { UIAvatar } from "~/components/ui/ui-avatar";
import Logo from "~/components/logo";
import {
  useTheme,
  type ColorTheme,
  type CustomThemeCss,
  type Theme,
} from "~/components/theme-provider";
import { ConversationSearchButton } from "~/components/conversation-search-button";
import { CustomThemeDialog } from "~/components/custom-theme-dialog";
import { getAssistantDisplayName } from "~/lib/display";
import { cn } from "~/lib/utils";
import { clearWebAuthToken } from "~/services/api";
import type {
  AssistantAvatar,
  AssistantProfile,
  AssistantTag,
  ConversationListDto,
  FolderDto,
} from "~/types";

const THEME_OPTIONS: Array<{
  value: Theme;
  labelKey: string;
  icon: React.ComponentType<{ className?: string }>;
}> = [
  {
    value: "light",
    labelKey: "theme_light",
    icon: Sun,
  },
  {
    value: "dark",
    labelKey: "theme_dark",
    icon: Moon,
  },
  {
    value: "system",
    labelKey: "theme_system",
    icon: Laptop,
  },
];

const COLOR_THEME_OPTIONS: Array<{
  value: ColorTheme;
  labelKey: string;
}> = [
  {
    value: "default",
    labelKey: "color_default",
  },
  {
    value: "custom",
    labelKey: "color_custom",
  },
];

const LANGUAGE_OPTIONS = [
  { value: "zh-CN", label: "简体中文" },
  { value: "en-US", label: "English" },
] as const;

type ConversationListItem =
  | { type: "pinned-header" }
  | { type: "date-header"; date: string; label: string }
  | { type: "item"; conversation: ConversationListDto };

function getDateLabel(date: dayjs.Dayjs, t: TFunction): string {
  const today = dayjs().startOf("day");
  const yesterday = today.subtract(1, "day");

  if (date.isSame(today, "day")) return t("conversation_sidebar.today");
  if (date.isSame(yesterday, "day")) return t("conversation_sidebar.yesterday");

  const native = date.toDate();
  const sameYear = date.year() === today.year();
  const formatter = new Intl.DateTimeFormat(undefined, {
    month: "short",
    day: "numeric",
    ...(sameYear ? {} : { year: "numeric" }),
  });
  return formatter.format(native);
}

function groupConversations(
  conversations: ConversationListDto[],
  t: TFunction,
): ConversationListItem[] {
  const items: ConversationListItem[] = [];
  const pinned = conversations.filter((c) => c.isPinned);
  const unpinned = conversations.filter((c) => !c.isPinned);

  if (pinned.length > 0) {
    items.push({ type: "pinned-header" });
    for (const c of pinned) {
      items.push({ type: "item", conversation: c });
    }
  }

  let lastDate: string | null = null;
  for (const c of unpinned) {
    const date = dayjs(c.updateAt).startOf("day");
    const dateKey = date.format("YYYY-MM-DD");
    if (dateKey !== lastDate) {
      items.push({ type: "date-header", date: dateKey, label: getDateLabel(date, t) });
      lastDate = dateKey;
    }
    items.push({ type: "item", conversation: c });
  }

  return items;
}

export interface ConversationSidebarProps {
  conversations: ConversationListDto[];
  activeId: string | null;
  loading: boolean;
  error: string | null;
  hasMore: boolean;
  loadMore: () => void;
  userName: string;
  userAvatar?: AssistantAvatar | null;
  assistants: AssistantProfile[];
  assistantTags: AssistantTag[];
  currentAssistantId: string | null;
  onSelect: (id: string) => void;
  onAssistantChange: (assistantId: string) => Promise<void>;
  onPin?: (id: string) => Promise<void>;
  onRegenerateTitle?: (id: string) => Promise<void>;
  onMoveToAssistant?: (id: string, assistantId: string) => Promise<void>;
  onUpdateTitle?: (id: string, title: string) => Promise<void>;
  onDelete?: (id: string) => Promise<void>;
  onCreateConversation?: () => void;
  /** #29 对策（Buliugu）：侧边栏下拉刷新——列表顶部下拉触发「强制同步一轮 + 重载当前会话与列表」。
   *  不传则不启用（无手势、无指示器）。 */
  onRefresh?: () => Promise<void> | void;
  webAuthEnabled?: boolean;
  folders?: FolderDto[];
  selectedFolderId?: string | null;
  onSelectFolder?: (folderId: string | null) => void;
  onCreateFolder?: (name: string) => Promise<void>;
  onRenameFolder?: (id: string, name: string) => Promise<void>;
  onDeleteFolder?: (id: string) => Promise<void>;
  onMoveToFolder?: (conversationId: string, folderId: string | null) => Promise<void>;
}

interface ConversationListRowProps {
  conversation: ConversationListDto;
  isActive: boolean;
  assistants: AssistantProfile[];
  folders: FolderDto[];
  onSelect: (id: string) => void;
  onPin?: (id: string) => Promise<void>;
  onRegenerateTitle?: (id: string) => Promise<void>;
  onMoveToAssistant?: (id: string, assistantId: string) => Promise<void>;
  onMoveToFolder?: (conversationId: string, folderId: string | null) => Promise<void>;
  onUpdateTitle?: (id: string, title: string) => Promise<void>;
  onDelete?: (id: string) => Promise<void>;
}

const ConversationListRow = React.memo(
  ({
    conversation,
    isActive,
    assistants,
    folders,
    onSelect,
    onPin,
    onRegenerateTitle,
    onMoveToAssistant,
    onMoveToFolder,
    onUpdateTitle,
    onDelete,
  }: ConversationListRowProps) => {
    const { t } = useTranslation();
    const [menuOpen, setMenuOpen] = React.useState(false);
    const [pendingAction, setPendingAction] = React.useState<string | null>(null);

    const moveTargets = React.useMemo(
      () => assistants.filter((assistant) => assistant.id !== conversation.assistantId),
      [assistants, conversation.assistantId],
    );

    const hasMenuAction = Boolean(
      onPin ||
      onRegenerateTitle ||
      onMoveToAssistant ||
      onMoveToFolder ||
      onUpdateTitle ||
      onDelete,
    );

    const runAction = React.useCallback(
      async (
        actionId: string,
        action: () => Promise<void>,
        messages?: { success?: string; error?: string },
      ) => {
        setPendingAction(actionId);
        try {
          await action();
          setMenuOpen(false);
          if (messages?.success) {
            toast.success(messages.success);
          }
        } catch (error) {
          console.error("Conversation action failed", error);
          toast.error(messages?.error ?? t("conversation_sidebar.action_failed_retry"));
        } finally {
          setPendingAction(null);
        }
      },
      [t],
    );
    return (
      <SidebarMenuItem>
        <DropdownMenu open={menuOpen} onOpenChange={setMenuOpen}>
          <SidebarMenuButton
            isActive={isActive}
            onClick={() => onSelect(conversation.id)}
            onContextMenu={(event) => {
              if (!hasMenuAction) return;
              event.preventDefault();
              setMenuOpen(true);
            }}
          >
            <span className="flex w-full items-center gap-2">
              <span className="flex-1 truncate">
                {conversation.title || t("conversation_sidebar.unnamed_conversation")}
              </span>
              {conversation.isPinned && <Pin className="size-3 text-primary" aria-hidden />}
              {conversation.isGenerating && (
                <span
                  className="inline-block size-2 rounded-full bg-emerald-500"
                  aria-label={t("conversation_sidebar.generating")}
                  title={t("conversation_sidebar.generating")}
                />
              )}
            </span>
          </SidebarMenuButton>

          {hasMenuAction && (
            <>
              <DropdownMenuTrigger asChild>
                <SidebarMenuAction
                  showOnHover
                  aria-label={t("conversation_sidebar.conversation_actions")}
                  title={t("conversation_sidebar.conversation_actions")}
                  disabled={pendingAction !== null}
                  // 按下瞬间菜单就弹出盖住按钮，:active 闪一下肉眼不可见；
                  // 改为菜单打开期间触发器保持高亮（foreground/10 叠底色，深浅主题都看得见），
                  // 作为可感知的按下反馈。
                  // 移动端默认隐藏三个点（列表更干净）：菜单入口走整行长按（onContextMenu）；
                  // 指针设备保持原逻辑（默认隐藏，hover/focus 显示）。
                  // 打开期间无论端都点亮触发器，让长按/悬停的用户知道菜单属于哪一行。
                  className="data-[state=open]:bg-foreground/10 data-[state=open]:text-foreground data-[state=open]:opacity-100 mob:pointer-events-none mob:opacity-0 mob:data-[state=open]:opacity-100"
                  onClick={(event) => {
                    event.stopPropagation();
                  }}
                >
                  <MoreHorizontal className="size-4" />
                </SidebarMenuAction>
              </DropdownMenuTrigger>
              <DropdownMenuContent side="right" align="start" className="w-48">
                {onPin && (
                  <DropdownMenuItem
                    disabled={pendingAction !== null}
                    onSelect={(event) => {
                      event.preventDefault();
                      void runAction(
                        "pin",
                        async () => {
                          await onPin(conversation.id);
                        },
                        {
                          success: conversation.isPinned
                            ? t("conversation_sidebar.unpin_success")
                            : t("conversation_sidebar.pin_success"),
                          error: conversation.isPinned
                            ? t("conversation_sidebar.unpin_failed")
                            : t("conversation_sidebar.pin_failed"),
                        },
                      );
                    }}
                  >
                    {conversation.isPinned ? (
                      <PinOff className="size-4" />
                    ) : (
                      <Pin className="size-4" />
                    )}
                    <span>
                      {conversation.isPinned
                        ? t("conversation_sidebar.unpin")
                        : t("conversation_sidebar.pin")}
                    </span>
                  </DropdownMenuItem>
                )}

                {onRegenerateTitle && (
                  <DropdownMenuItem
                    disabled={pendingAction !== null}
                    onSelect={(event) => {
                      event.preventDefault();
                      void runAction(
                        "regenerate-title",
                        async () => {
                          await onRegenerateTitle(conversation.id);
                        },
                        {
                          success: t("conversation_sidebar.regenerate_title_success"),
                          error: t("conversation_sidebar.regenerate_title_failed"),
                        },
                      );
                    }}
                  >
                    <RefreshCw className="size-4" />
                    <span>{t("conversation_sidebar.regenerate_title")}</span>
                  </DropdownMenuItem>
                )}

                {onUpdateTitle && (
                  <DropdownMenuItem
                    disabled={pendingAction !== null}
                    onSelect={async (event) => {
                      event.preventDefault();
                      const nextTitle = (
                        await promptDialog({
                          title: t("conversation_sidebar.edit_title_prompt"),
                          defaultValue: conversation.title,
                        })
                      )?.trim();
                      if (nextTitle == null) {
                        return;
                      }
                      if (nextTitle.length === 0) {
                        toast.error(t("conversation_sidebar.title_empty"));
                        return;
                      }
                      if (nextTitle === conversation.title) {
                        return;
                      }
                      void runAction(
                        "update-title",
                        async () => {
                          await onUpdateTitle(conversation.id, nextTitle);
                        },
                        {
                          success: t("conversation_sidebar.title_updated"),
                          error: t("conversation_sidebar.title_update_failed"),
                        },
                      );
                    }}
                  >
                    <Pencil className="size-4" />
                    <span>{t("conversation_sidebar.edit_title")}</span>
                  </DropdownMenuItem>
                )}

                {onMoveToAssistant && (
                  <DropdownMenuSub>
                    <DropdownMenuSubTrigger
                      disabled={pendingAction !== null || moveTargets.length === 0}
                    >
                      <MoveRight className="size-4" />
                      <span>{t("conversation_sidebar.move_to_assistant")}</span>
                    </DropdownMenuSubTrigger>
                    <DropdownMenuSubContent>
                      {moveTargets.length === 0 ? (
                        <DropdownMenuItem disabled>
                          {t("conversation_sidebar.no_available_assistants")}
                        </DropdownMenuItem>
                      ) : (
                        moveTargets.map((assistant) => (
                          <DropdownMenuItem
                            key={assistant.id}
                            disabled={pendingAction !== null}
                            onSelect={(event) => {
                              event.preventDefault();
                              void runAction(
                                `move:${assistant.id}`,
                                async () => {
                                  await onMoveToAssistant(conversation.id, assistant.id);
                                },
                                {
                                  success: t("conversation_sidebar.moved_to_assistant", {
                                    assistant: getAssistantDisplayName(assistant.name),
                                  }),
                                  error: t("conversation_sidebar.move_conversation_failed"),
                                },
                              );
                            }}
                          >
                            {getAssistantDisplayName(assistant.name)}
                          </DropdownMenuItem>
                        ))
                      )}
                    </DropdownMenuSubContent>
                  </DropdownMenuSub>
                )}

                {onMoveToFolder && (
                  <DropdownMenuSub>
                    <DropdownMenuSubTrigger disabled={pendingAction !== null}>
                      <FolderInput className="size-4" />
                      <span>{t("conversation_sidebar.move_to_folder")}</span>
                    </DropdownMenuSubTrigger>
                    <DropdownMenuSubContent>
                      <DropdownMenuItem
                        disabled={pendingAction !== null || !conversation.folderId}
                        onSelect={(event) => {
                          event.preventDefault();
                          void runAction(
                            "move-folder:none",
                            async () => {
                              await onMoveToFolder(conversation.id, null);
                            },
                            {
                              success: t("conversation_sidebar.moved_to_folder_none"),
                              error: t("conversation_sidebar.move_conversation_failed"),
                            },
                          );
                        }}
                      >
                        <span>{t("conversation_sidebar.remove_from_folder")}</span>
                      </DropdownMenuItem>
                      {folders.length > 0 && <DropdownMenuSeparator />}
                      {folders.map((folder) => (
                        <DropdownMenuItem
                          key={folder.id}
                          disabled={pendingAction !== null || folder.id === conversation.folderId}
                          onSelect={(event) => {
                            event.preventDefault();
                            void runAction(
                              `move-folder:${folder.id}`,
                              async () => {
                                await onMoveToFolder(conversation.id, folder.id);
                              },
                              {
                                success: t("conversation_sidebar.moved_to_folder", {
                                  folder: folder.name,
                                }),
                                error: t("conversation_sidebar.move_conversation_failed"),
                              },
                            );
                          }}
                        >
                          <Folder className="size-4" />
                          <span className="truncate">{folder.name}</span>
                          {folder.id === conversation.folderId && (
                            <Check className="ml-auto size-4" />
                          )}
                        </DropdownMenuItem>
                      ))}
                    </DropdownMenuSubContent>
                  </DropdownMenuSub>
                )}

                {onDelete && (
                  <>
                    <DropdownMenuSeparator />
                    <DropdownMenuItem
                      variant="destructive"
                      disabled={pendingAction !== null}
                      onSelect={async (event) => {
                        event.preventDefault();
                        if (
                          !(await confirmDialog({
                            title: t("conversation_sidebar.delete_confirm"),
                            destructive: true,
                          }))
                        ) {
                          return;
                        }
                        void runAction(
                          "delete",
                          async () => {
                            await onDelete(conversation.id);
                          },
                          {
                            success: t("conversation_sidebar.delete_success"),
                            error: t("conversation_sidebar.delete_failed"),
                          },
                        );
                      }}
                    >
                      <Trash2 className="size-4" />
                      <span>{t("conversation_sidebar.delete_conversation")}</span>
                    </DropdownMenuItem>
                  </>
                )}
              </DropdownMenuContent>
            </>
          )}
        </DropdownMenu>
      </SidebarMenuItem>
    );
  },
);

function resolveLanguage(language: string): (typeof LANGUAGE_OPTIONS)[number]["value"] {
  return language.startsWith("zh") ? "zh-CN" : "en-US";
}

function SettingsButton() {
  const navigate = useNavigate();
  const { t } = useTranslation();
  return (
    <Button
      variant="ghost"
      size="icon-sm"
      className="text-foreground"
      type="button"
      onClick={(event) => {
        // 安卓「应用启动」式转场：灰块 + Settings2 图标从这个按钮放大盖屏 → 切入设置宫格
        const rect = event.currentTarget.getBoundingClientRect();
        openSettingsZoom(
          { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
          ZOOM_BLOCK_COLOR,
          Settings2,
          "/settings",
          navigate,
          "/", // 从宫格返回主页时缩回这个按钮
          "button[data-zoom-icon]", // 从宫格返回主页时，在主页重挂载后实测这个按钮的新矩形
        );
      }}
      data-zoom-icon
      aria-label={t("settings_page.title")}
      title={t("settings_page.title")}
    >
      <Settings2 className="size-4" />
    </Button>
  );
}

function LanguageSwitcher() {
  const { i18n } = useTranslation();
  const currentLanguage = resolveLanguage(i18n.resolvedLanguage ?? i18n.language);
  const currentOption =
    LANGUAGE_OPTIONS.find((option) => option.value === currentLanguage) ?? LANGUAGE_OPTIONS[0];

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          className="text-foreground"
          type="button"
          aria-label={`Language: ${currentOption.label}`}
          title={`Language: ${currentOption.label}`}
        >
          <Languages className="size-4" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent className="w-40" side="top" align="end">
        <DropdownMenuLabel>Language</DropdownMenuLabel>
        {LANGUAGE_OPTIONS.map((option) => {
          const selected = option.value === currentLanguage;
          return (
            <DropdownMenuItem
              key={option.value}
              onClick={() => {
                void i18n.changeLanguage(option.value);
              }}
            >
              <span className="flex-1">{option.label}</span>
              <Check className={selected ? "size-4" : "size-4 opacity-0"} />
            </DropdownMenuItem>
          );
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

interface FolderBarProps {
  folders: FolderDto[];
  selectedFolderId: string | null;
  onSelect: (folderId: string | null) => void;
  onCreate?: (name: string) => Promise<void>;
  onRename?: (id: string, name: string) => Promise<void>;
  onDelete?: (id: string) => Promise<void>;
}

function FolderBar({
  folders,
  selectedFolderId,
  onSelect,
  onCreate,
  onRename,
  onDelete,
}: FolderBarProps) {
  const { t } = useTranslation();

  const handleCreate = React.useCallback(async () => {
    if (!onCreate) return;
    const name = (
      await promptDialog({ title: t("conversation_sidebar.folder_name_prompt") })
    )?.trim();
    if (!name) return;
    void onCreate(name).catch((folderError) => {
      console.error("Create folder failed", folderError);
      toast.error(t("conversation_sidebar.folder_create_failed"));
    });
  }, [onCreate, t]);

  const handleRename = React.useCallback(
    async (folder: FolderDto) => {
      if (!onRename) return;
      const name = (
        await promptDialog({
          title: t("conversation_sidebar.folder_rename_prompt"),
          defaultValue: folder.name,
        })
      )?.trim();
      if (!name || name === folder.name) return;
      void onRename(folder.id, name).catch((folderError) => {
        console.error("Rename folder failed", folderError);
        toast.error(t("conversation_sidebar.folder_rename_failed"));
      });
    },
    [onRename, t],
  );

  const handleDelete = React.useCallback(
    async (folder: FolderDto) => {
      if (!onDelete) return;
      if (
        !(await confirmDialog({
          title: t("conversation_sidebar.folder_delete_confirm", { folder: folder.name }),
          destructive: true,
        }))
      ) {
        return;
      }
      void onDelete(folder.id).catch((folderError) => {
        console.error("Delete folder failed", folderError);
        toast.error(t("conversation_sidebar.folder_delete_failed"));
      });
    },
    [onDelete, t],
  );

  return (
    <div className="flex items-center gap-1.5 overflow-x-auto px-1 pb-1 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
      <button
        type="button"
        onClick={() => onSelect(null)}
        className={cn(
          "inline-flex shrink-0 items-center gap-1 rounded-full px-3 py-1 text-xs font-medium transition mob:min-h-8",
          selectedFolderId === null
            ? "bg-primary text-primary-foreground"
            : "bg-muted text-muted-foreground hover:bg-muted/80 active:opacity-70",
        )}
      >
        {t("conversation_sidebar.folder_all")}
      </button>

      {folders.map((folder) => {
        const selected = folder.id === selectedFolderId;
        return (
          <DropdownMenu key={folder.id}>
            <div
              role="button"
              tabIndex={0}
              onClick={() => onSelect(folder.id)}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  event.preventDefault();
                  onSelect(folder.id);
                }
              }}
              onContextMenu={(event) => {
                if (!onRename && !onDelete) return;
                event.preventDefault();
              }}
              className={cn(
                "inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-full px-3 py-1 text-xs font-medium transition mob:min-h-8",
                selected
                  ? "bg-primary text-primary-foreground"
                  : "bg-muted text-muted-foreground hover:bg-muted/80 active:opacity-70",
              )}
            >
              <Folder className="size-3" />
              <span className="max-w-[8rem] truncate">{folder.name}</span>
              {(onRename || onDelete) && (
                <DropdownMenuTrigger asChild>
                  <span
                    role="button"
                    tabIndex={-1}
                    aria-label={t("conversation_sidebar.folder_actions")}
                    onClick={(event) => event.stopPropagation()}
                    className="ml-0.5 inline-flex items-center opacity-70 hover:opacity-100"
                  >
                    <MoreHorizontal className="size-3" />
                  </span>
                </DropdownMenuTrigger>
              )}
            </div>
            <DropdownMenuContent side="bottom" align="start" className="w-40">
              {onRename && (
                <DropdownMenuItem onSelect={() => handleRename(folder)}>
                  <Pencil className="size-4" />
                  <span>{t("conversation_sidebar.folder_rename")}</span>
                </DropdownMenuItem>
              )}
              {onDelete && (
                <DropdownMenuItem variant="destructive" onSelect={() => handleDelete(folder)}>
                  <Trash2 className="size-4" />
                  <span>{t("conversation_sidebar.folder_delete")}</span>
                </DropdownMenuItem>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
        );
      })}

      {onCreate && (
        <button
          type="button"
          onClick={handleCreate}
          aria-label={t("conversation_sidebar.folder_create")}
          title={t("conversation_sidebar.folder_create")}
          className="inline-flex shrink-0 items-center gap-1 rounded-full bg-muted px-2.5 py-1 text-xs font-medium text-muted-foreground transition hover:bg-muted/80 active:opacity-70"
        >
          <FolderPlus className="size-3.5" />
        </button>
      )}
    </div>
  );
}

export const ConversationSidebar = React.memo(
  ({
    conversations,
    activeId,
    loading,
    error,
    hasMore,
    loadMore,
    userName,
    userAvatar,
    assistants,
    assistantTags,
    currentAssistantId,
    onSelect,
    onAssistantChange,
    onPin,
    onRegenerateTitle,
    onMoveToAssistant,
    onUpdateTitle,
    onDelete,
    onCreateConversation,
    onRefresh,
    webAuthEnabled = false,
    folders = [],
    selectedFolderId = null,
    onSelectFolder,
    onCreateFolder,
    onRenameFolder,
    onDeleteFolder,
    onMoveToFolder,
  }: ConversationSidebarProps) => {
    const { t, i18n } = useTranslation();
    const { theme, setTheme, colorTheme, setColorTheme, customThemeCss, setCustomThemeCss } =
      useTheme();
    const navigate = useNavigate();
    const isMobile = useIsMobile();

    const [pickerOpen, setPickerOpen] = React.useState(false);
    const [customThemeOpen, setCustomThemeOpen] = React.useState(false);
    const [selectedTagIds, setSelectedTagIds] = React.useState<string[]>([]);
    const [switchingAssistantId, setSwitchingAssistantId] = React.useState<string | null>(null);
    const [switchError, setSwitchError] = React.useState<string | null>(null);
    const [showBackToTop, setShowBackToTop] = React.useState(false);

    const currentTheme = theme;
    const currentThemeOption =
      THEME_OPTIONS.find((option) => option.value === currentTheme) ?? THEME_OPTIONS[2];
    const CurrentThemeIcon = currentThemeOption.icon;
    const currentColorThemeOption =
      COLOR_THEME_OPTIONS.find((option) => option.value === colorTheme) ?? COLOR_THEME_OPTIONS[0];

    const handleCustomThemeSave = React.useCallback(
      (themeCss: CustomThemeCss) => {
        setCustomThemeCss(themeCss);
        setColorTheme("custom");
        toast.success(t("conversation_sidebar.custom_theme_saved"));
      },
      [setColorTheme, setCustomThemeCss, t],
    );

    const currentAssistant = React.useMemo(
      () =>
        assistants.find((assistant) => assistant.id === currentAssistantId) ??
        assistants[0] ??
        null,
      [assistants, currentAssistantId],
    );

    const groupedItems = React.useMemo(
      () => groupConversations(conversations, t),
      [conversations, i18n.resolvedLanguage, t],
    );

    const filteredAssistants = React.useMemo(() => {
      if (selectedTagIds.length === 0) {
        return assistants;
      }
      return assistants.filter((assistant) =>
        assistant.tags.some((tagId) => selectedTagIds.includes(tagId)),
      );
    }, [assistants, selectedTagIds]);

    const toggleTag = React.useCallback((tagId: string) => {
      setSelectedTagIds((current) =>
        current.includes(tagId) ? current.filter((id) => id !== tagId) : [...current, tagId],
      );
    }, []);

    const handleAssistantSelect = React.useCallback(
      async (assistantId: string) => {
        if (assistantId === currentAssistantId) {
          setPickerOpen(false);
          return;
        }
        setSwitchError(null);
        setSwitchingAssistantId(assistantId);
        try {
          await onAssistantChange(assistantId);
          setPickerOpen(false);
        } catch (switchAssistantError) {
          if (switchAssistantError instanceof Error) {
            setSwitchError(switchAssistantError.message);
          } else {
            setSwitchError(t("conversation_sidebar.switch_assistant_failed"));
          }
        } finally {
          setSwitchingAssistantId(null);
        }
      },
      [currentAssistantId, onAssistantChange],
    );

    // 助手选项列表：移动端/桌面端共用行内容，仅外层滚动容器不同——
    // 移动端原生滚动 + 高度上限让弹窗贴合内容（不再固定 380px 撑出大片空白），
    // 桌面端保持 ScrollArea 固定高度不变。
    const assistantOptionList = (
      <>
        {filteredAssistants.map((assistant) => {
          const selected = assistant.id === currentAssistantId;
          const switching = switchingAssistantId === assistant.id;
          const displayName = getAssistantDisplayName(assistant.name);
          return (
            <button
              key={assistant.id}
              type="button"
              className={cn(
                // 移动端：无边框卡片、52px 触控行高；选中项整行底色高亮（显示范围更大）
                "flex min-h-[52px] w-full items-center gap-3 rounded-lg px-4 text-left transition hover:bg-muted active:opacity-70",
                selected && "bg-accent/60",
                // 桌面端：维持原有带边框紧凑样式
                "desk:min-h-0 desk:border desk:px-3 desk:py-2",
                selected && "desk:bg-transparent",
              )}
              onClick={() => void handleAssistantSelect(assistant.id)}
              disabled={switchingAssistantId !== null}
            >
              <UIAvatar size="sm" name={displayName} avatar={assistant.avatar} />
              <span className="min-w-0 flex-1 truncate text-sm">{displayName}</span>
              {selected && !switching && (
                <Badge variant="secondary" className="gap-1">
                  <Check className="size-3" />
                  {t("conversation_sidebar.current")}
                </Badge>
              )}
              {switching && (
                <Badge variant="secondary" className="text-xs">
                  {t("conversation_sidebar.switching")}
                </Badge>
              )}
            </button>
          );
        })}
        {filteredAssistants.length === 0 && (
          <div className="rounded-md border border-dashed px-3 py-8 text-center text-sm text-muted-foreground">
            {t("conversation_sidebar.no_assistants_by_tag")}
          </div>
        )}
      </>
    );

    const handleBackToTop = React.useCallback(() => {
      const scrollContainer = document.getElementById("conversationScrollTarget");
      if (!scrollContainer) return;
      scrollContainer.scrollTo({ top: 0, behavior: "smooth" });
    }, []);

    const handleWebLogout = React.useCallback(() => {
      clearWebAuthToken();
      toast.success("Web session cleared");
      window.location.reload();
    }, []);

    React.useEffect(() => {
      // 与下拉刷新同款委托修复：旋转屏 isMobile 翻转 → 侧栏内部结构重建 →
      // 绑在旧滚动节点上的监听被孤儿化，回顶按钮显隐从此失灵（既有同类 bug）。
      // scroll 不冒泡，用捕获阶段 + 按容器 id 过滤。
      const handleScroll = (event: Event) => {
        const el = event.target as HTMLElement | null;
        if (!el || el.id !== "conversationScrollTarget") return;
        setShowBackToTop(el.scrollTop > 240);
      };
      document.addEventListener("scroll", handleScroll, { capture: true, passive: true });
      const initial = document.getElementById("conversationScrollTarget");
      setShowBackToTop((initial?.scrollTop ?? 0) > 240);
      return () => {
        document.removeEventListener("scroll", handleScroll, { capture: true });
      };
    }, [conversations.length]);

    // #29 对策：侧边栏下拉刷新。滚动容器由 InfiniteScrollArea 挂载；旋转屏
    // isMobile 翻转 → 侧栏内部结构重建 → 滚动节点被替换，绑节点的监听会孤儿化
    // （平板实测：旋转后下拉完全失效直到重启，Buliugu 报）。改 document 事件
    // 委托 + 每次事件现查容器，内部任何重建都不受影响。touchmove 原生
    // passive:false 阻止系统 overscroll 回弹（React 合成事件默认 passive 不行）。
    const PULL_MAX = 64;
    const PULL_THRESHOLD = 44;
    const [pullY, setPullY] = React.useState(0);
    const [pullDragging, setPullDragging] = React.useState(false);
    const [refreshing, setRefreshing] = React.useState(false);
    const onRefreshRef = React.useRef(onRefresh);
    onRefreshRef.current = onRefresh;
    const pullRef = React.useRef({ startY: null as number | null, pulling: false });
    const pullYRef = React.useRef(0);
    const refreshingRef = React.useRef(false);

    const updatePullY = React.useCallback((value: number) => {
      pullYRef.current = value;
      setPullY(value);
    }, []);

    React.useEffect(() => {
      if (!onRefresh) return;

      const getScrollEl = () => document.getElementById("conversationScrollTarget");
      // 触点须在滚动容器内（touch 事件 target 固定为 touchstart 时的节点）
      const inList = (event: TouchEvent): HTMLElement | null => {
        const el = getScrollEl();
        const target = event.target as Node | null;
        if (!el || !target || !el.contains(target)) return null;
        return el;
      };

      const onTouchStart = (event: TouchEvent) => {
        const el = inList(event);
        if (refreshingRef.current || !el || el.scrollTop > 0) {
          pullRef.current = { startY: null, pulling: false };
          return;
        }
        pullRef.current = { startY: event.touches[0]?.clientY ?? null, pulling: false };
      };
      const onTouchMove = (event: TouchEvent) => {
        const { startY } = pullRef.current;
        if (startY === null || refreshingRef.current) return;
        const el = inList(event);
        if (!el) {
          pullRef.current = { startY: null, pulling: false };
          setPullDragging(false);
          updatePullY(0);
          return;
        }
        if (el.scrollTop > 0) {
          // 容器已滚离顶部：放弃本手势
          pullRef.current.pulling = false;
          setPullDragging(false);
          updatePullY(0);
          return;
        }
        const dy = (event.touches[0]?.clientY ?? startY) - startY;
        if (dy > 0) {
          event.preventDefault();
          pullRef.current.pulling = true;
          setPullDragging(true);
          updatePullY(Math.min(dy * 0.5, PULL_MAX));
        } else {
          pullRef.current.pulling = false;
          setPullDragging(false);
          updatePullY(0);
        }
      };
      const onTouchEnd = () => {
        const reached = pullRef.current.pulling && pullYRef.current >= PULL_THRESHOLD;
        pullRef.current = { startY: null, pulling: false };
        setPullDragging(false);
        updatePullY(0);
        const refresh = onRefreshRef.current;
        if (!reached || !refresh) return;
        refreshingRef.current = true;
        setRefreshing(true);
        void Promise.resolve(refresh())
          .catch((error) => {
            console.error("sidebar pull refresh failed", error);
          })
          .finally(() => {
            refreshingRef.current = false;
            setRefreshing(false);
          });
      };

      document.addEventListener("touchstart", onTouchStart, { passive: true });
      document.addEventListener("touchmove", onTouchMove, { passive: false });
      document.addEventListener("touchend", onTouchEnd);
      document.addEventListener("touchcancel", onTouchEnd);
      return () => {
        document.removeEventListener("touchstart", onTouchStart);
        document.removeEventListener("touchmove", onTouchMove);
        document.removeEventListener("touchend", onTouchEnd);
        document.removeEventListener("touchcancel", onTouchEnd);
      };
    }, [onRefresh, updatePullY]);

    return (
      <Sidebar collapsible="offcanvas" variant="floating" className="longwave-sidebar-panel">
        <SidebarHeader>
          {/* 品牌彩条：2px 高，宽度跟随面板（负外扩 6.5px×2 抵消内缩，露出 3px 圆弧），三色横向渐变。
              不能写死 315px——手机抽屉面板更窄时会溢出到遮罩上 */}
          <div
            className="-mx-[6.5px] -mt-[9px] h-[2px] w-[calc(100%+13px)] rounded-t-[3px]"
            style={{
              background:
                "linear-gradient(90deg, #cc00c0 0%, #cc00c0 20%, #fe6400 56%, #fe6400 68%, #00cc94 100%)",
            }}
          />
          <div className="flex items-center gap-4 px-2.5 pt-2 pb-3">
            <Logo className="size-10 shrink-0 text-black dark:text-white" />
            <span className="longwave-wordmark shrink-0">LONGWAVE</span>
          </div>
          <div className="flex items-center gap-3 rounded-lg px-2.5 py-2.5">
            <UIAvatar
              size="default"
              name={userName}
              avatar={userAvatar}
              className="ring-1 ring-sidebar-border/70"
            />
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm font-medium leading-none">{userName}</div>
              <div className="mt-1 truncate text-xs text-muted-foreground">
                {t("conversation_sidebar.welcome_back")}
              </div>
            </div>
            {/* 快速链接：直达「终端账号」页（忽略边界语言，隐形 ghost，hover 才出底色）；
                走缩放转场栈：灰块从图标爆发直达子页，页内返回键倒放缩回这颗图标（backTo="/"） */}
            <button
              type="button"
              aria-label={t("settings_page.entry_account")}
              title={t("settings_page.entry_account")}
              data-zoom-hero="account"
              className="shrink-0 rounded-md p-1.5 text-muted-foreground outline-none transition hover:bg-accent hover:text-foreground active:scale-90 active:bg-foreground/10 focus-visible:ring-ring/50 focus-visible:ring-[3px] mob:focus-visible:ring-0"
              onClick={(event) => {
                const rect = event.currentTarget.getBoundingClientRect();
                openSettingsZoom(
                  { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
                  ZOOM_BLOCK_COLOR,
                  Terminal,
                  "/settings/account",
                  navigate,
                  "/",
                  "[data-zoom-hero='account']",
                  // 落空（抽屉收起）时提速滑向左上角外——这颗按钮在抽屉顶部，干脆离场
                  "corner",
                );
              }}
            >
              <Terminal className="size-4" />
            </button>
          </div>
        </SidebarHeader>
        <SidebarContent className="min-h-0">
          <SidebarGroup>
            <div className="space-y-1">
              <Button
                variant="ghost"
                size="sm"
                className="w-full justify-start mob:min-h-10"
                onClick={onCreateConversation}
              >
                <Plus className="size-4" />
                {t("conversation_sidebar.new_conversation")}
              </Button>

              <ConversationSearchButton onSelect={onSelect} />
            </div>
          </SidebarGroup>

          <SidebarGroup className="flex min-h-0 flex-1 flex-col">
            <SidebarGroupLabel>{t("conversation_sidebar.conversations")}</SidebarGroupLabel>
            {onSelectFolder && (
              <FolderBar
                folders={folders}
                selectedFolderId={selectedFolderId}
                onSelect={onSelectFolder}
                onCreate={onCreateFolder}
                onRename={onRenameFolder}
                onDelete={onDeleteFolder}
              />
            )}
            {onRefresh && (
              <div
                aria-hidden
                className={cn(
                  "flex items-center justify-center overflow-hidden text-muted-foreground",
                  pullDragging ? "transition-none" : "transition-[height] duration-200",
                )}
                style={{ height: refreshing ? 40 : pullY }}
              >
                {/* 方形刷新图标（Buliugu：圆形太圆，换 RotateCwSquare 对齐全局方形语言） */}
                <RotateCwSquare className={cn("size-4", refreshing && "animate-spin")} />
                {refreshing && (
                  <span className="ml-2 text-xs">{t("conversation_sidebar.refreshing")}</span>
                )}
              </div>
            )}
            <InfiniteScrollArea
              dataLength={conversations.length}
              next={loadMore}
              hasMore={hasMore}
              scrollTargetId="conversationScrollTarget"
            >
              <SidebarMenu>
                {loading && (
                  <SidebarMenuItem>
                    <div className="px-2 py-2 text-xs text-muted-foreground">
                      {t("conversation_sidebar.loading")}
                    </div>
                  </SidebarMenuItem>
                )}
                {error && (
                  <SidebarMenuItem>
                    <div className="px-2 py-2 text-xs text-destructive">{error}</div>
                  </SidebarMenuItem>
                )}
                {!loading && !error && conversations.length === 0 && (
                  <SidebarMenuItem>
                    <div className="px-2 py-2 text-xs text-muted-foreground">
                      {t("conversation_sidebar.no_conversations")}
                    </div>
                  </SidebarMenuItem>
                )}
                {groupedItems.map((listItem) => {
                  if (listItem.type === "pinned-header") {
                    return (
                      <SidebarMenuItem key="pinned_header">
                        <div className="flex items-center gap-1.5 px-2 py-1.5 text-xs font-semibold text-primary">
                          <Pin className="size-3" />
                          {t("conversation_sidebar.pinned")}
                        </div>
                      </SidebarMenuItem>
                    );
                  }
                  if (listItem.type === "date-header") {
                    return (
                      <SidebarMenuItem key={`date_${listItem.date}`}>
                        <div className="px-2 py-1.5 text-xs font-medium text-muted-foreground/70">
                          {listItem.label}
                        </div>
                      </SidebarMenuItem>
                    );
                  }
                  const item = listItem.conversation;
                  return (
                    <ConversationListRow
                      key={item.id}
                      conversation={item}
                      isActive={item.id === activeId}
                      assistants={assistants}
                      folders={folders}
                      onSelect={onSelect}
                      onPin={onPin}
                      onRegenerateTitle={onRegenerateTitle}
                      onMoveToAssistant={onMoveToAssistant}
                      onMoveToFolder={onMoveToFolder}
                      onUpdateTitle={onUpdateTitle}
                      onDelete={onDelete}
                    />
                  );
                })}
              </SidebarMenu>
            </InfiniteScrollArea>
            {showBackToTop && (
              <div className="pointer-events-none absolute right-0 bottom-4 left-0 flex justify-center">
                <Button
                  type="button"
                  variant="secondary"
                  size="icon-sm"
                  className="pointer-events-auto shadow-sm"
                  aria-label={t("conversation_sidebar.back_to_top")}
                  title={t("conversation_sidebar.back_to_top")}
                  onClick={handleBackToTop}
                >
                  <ArrowUp className="size-4" />
                </Button>
              </div>
            )}
          </SidebarGroup>
        </SidebarContent>
        <SidebarFooter className="gap-[15px]">
          <Dialog
            open={pickerOpen}
            onOpenChange={(open) => {
              setPickerOpen(open);
              if (!open) {
                setSwitchError(null);
              }
            }}
          >
            {/* 助手选项：对齐上方用户行的样式语言——无边框无底色，头像+名字直接摆在侧栏上；
                整行隐形可点开切换器，头像圆钮独立跳该助手的三级设置页 */}
            <div className="relative ml-[6px] h-[48px] w-[260px]">
              <DialogTrigger asChild>
                <button
                  type="button"
                  className="absolute inset-0 flex items-center gap-3 rounded-lg pl-[54px] pr-4 text-left text-sm font-medium leading-none text-foreground outline-none transition-colors hover:bg-accent active:opacity-70 focus-visible:ring-ring/50 focus-visible:ring-[3px]"
                >
                  <span className="min-w-0 flex-1 truncate">
                    {currentAssistant
                      ? getAssistantDisplayName(currentAssistant.name)
                      : t("conversation_sidebar.select_assistant")}
                  </span>
                </button>
              </DialogTrigger>
              {currentAssistant && (
                <button
                  type="button"
                  aria-label={t("settings_page.assistants")}
                  title={t("settings_page.assistants")}
                  data-zoom-hero="assistant"
                  className="absolute top-1/2 left-2.5 size-[38px] -translate-y-1/2 rounded-full outline-none transition hover:opacity-80 active:scale-90 active:opacity-60 focus-visible:ring-ring/50 focus-visible:ring-[3px] mob:focus-visible:ring-0"
                  onClick={(event) => {
                    // 走缩放转场栈：灰块从头像圆钮爆发直达该助手的三级页，页内返回键缩回这枚头像（backTo="/"）
                    const rect = event.currentTarget.getBoundingClientRect();
                    const heroName = getAssistantDisplayName(currentAssistant.name);
                    const heroAvatar = currentAssistant.avatar;
                    openSettingsZoom(
                      { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
                      ZOOM_BLOCK_COLOR,
                      () => (
                        <UIAvatar
                          name={heroName}
                          avatar={heroAvatar}
                          className="size-4 rounded-full"
                        />
                      ),
                      `/settings/assistants/${currentAssistant.id}`,
                      navigate,
                      "/",
                      "[data-zoom-hero='assistant']",
                    );
                  }}
                >
                  <UIAvatar
                    name={getAssistantDisplayName(currentAssistant.name)}
                    avatar={currentAssistant.avatar}
                    className="size-full rounded-full ring-1 ring-sidebar-border/70"
                  />
                </button>
              )}
            </div>
            <DialogContent
              // 移动端不显示叉号：点遮罩/选择助手即关闭，腾出标题栏空间
              showCloseButton={!isMobile}
              className="max-h-[80svh] max-w-xl overflow-hidden p-0 mob:w-[calc(100%-2.5rem)]"
            >
              <DialogHeader className="border-b px-4 py-3 desk:px-6 desk:py-4">
                <DialogTitle>{t("conversation_sidebar.select_assistant")}</DialogTitle>
              </DialogHeader>
              <div className="space-y-3 px-4 py-3 desk:space-y-4 desk:px-6 desk:py-4">
                {assistantTags.length > 0 && (
                  <div className="flex flex-wrap gap-2">
                    {assistantTags.map((tag) => {
                      const selected = selectedTagIds.includes(tag.id);
                      return (
                        <Button
                          key={tag.id}
                          type="button"
                          size="sm"
                          variant={selected ? "default" : "outline"}
                          onClick={() => toggleTag(tag.id)}
                        >
                          {tag.name}
                        </Button>
                      );
                    })}
                  </div>
                )}

                {switchError && (
                  <div className="rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive">
                    {switchError}
                  </div>
                )}

                {isMobile ? (
                  <div className="max-h-[45svh] space-y-1 overflow-y-auto overscroll-contain">
                    {assistantOptionList}
                  </div>
                ) : (
                  <ScrollArea className="h-[380px]">
                    <div className="space-y-2">{assistantOptionList}</div>
                  </ScrollArea>
                )}
              </div>
            </DialogContent>
          </Dialog>

          <CustomThemeDialog
            open={customThemeOpen}
            onOpenChange={setCustomThemeOpen}
            initialCss={customThemeCss}
            onSave={handleCustomThemeSave}
          />

          <div className="longwave-icon-row ml-[10px] flex items-center gap-[14px]">
            {webAuthEnabled && (
              <Button
                variant="ghost"
                size="icon-sm"
                className="text-foreground"
                type="button"
                onClick={handleWebLogout}
                aria-label="Clear web session"
                title="Clear web session"
              >
                <LogOut className="size-4" />
              </Button>
            )}

            <SettingsButton />

            <LanguageSwitcher />

            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  className="text-foreground"
                  type="button"
                  aria-label={t("conversation_sidebar.theme_mode_label", {
                    label: t(`conversation_sidebar.${currentThemeOption.labelKey}`),
                  })}
                  title={t("conversation_sidebar.theme_mode_label", {
                    label: t(`conversation_sidebar.${currentThemeOption.labelKey}`),
                  })}
                >
                  <CurrentThemeIcon className="size-4" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent className="w-44" side="top" align="end">
                <DropdownMenuLabel>{t("conversation_sidebar.theme_mode")}</DropdownMenuLabel>
                {THEME_OPTIONS.map((option) => {
                  const selected = option.value === currentTheme;
                  const ThemeOptionIcon = option.icon;
                  return (
                    <DropdownMenuItem
                      key={option.value}
                      onClick={() => {
                        setTheme(option.value);
                      }}
                    >
                      <ThemeOptionIcon className="size-4" />
                      <span className="flex-1">{t(`conversation_sidebar.${option.labelKey}`)}</span>
                      <Check className={selected ? "size-4" : "size-4 opacity-0"} />
                    </DropdownMenuItem>
                  );
                })}
              </DropdownMenuContent>
            </DropdownMenu>

            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  className="text-foreground"
                  type="button"
                  aria-label={t("conversation_sidebar.theme_color_label", {
                    label: t(`conversation_sidebar.${currentColorThemeOption.labelKey}`),
                  })}
                  title={t("conversation_sidebar.theme_color_label", {
                    label: t(`conversation_sidebar.${currentColorThemeOption.labelKey}`),
                  })}
                >
                  <Palette className="size-4" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent className="w-44" side="top" align="end">
                <DropdownMenuLabel>{t("conversation_sidebar.theme_color")}</DropdownMenuLabel>
                {COLOR_THEME_OPTIONS.map((option) => {
                  const selected = option.value === colorTheme;
                  return (
                    <DropdownMenuItem
                      key={option.value}
                      onClick={() => {
                        setColorTheme(option.value);
                      }}
                    >
                      <span className="flex-1">{t(`conversation_sidebar.${option.labelKey}`)}</span>
                      <Check className={selected ? "size-4" : "size-4 opacity-0"} />
                    </DropdownMenuItem>
                  );
                })}
                <DropdownMenuSeparator />
                <DropdownMenuItem
                  onClick={() => {
                    setCustomThemeOpen(true);
                  }}
                >
                  <span className="flex-1">{t("conversation_sidebar.edit_custom_css")}</span>
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
        </SidebarFooter>
      </Sidebar>
    );
  },
);
