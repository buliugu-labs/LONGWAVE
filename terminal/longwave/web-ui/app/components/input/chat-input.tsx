import * as React from "react";

import { fileTypeFromBuffer } from "file-type";
import {
  ArrowUp,
  File,
  FileDown,
  Image,
  LoaderCircle,
  Maximize2,
  Mic,
  Minimize2,
  PackageIcon,
  Plus,
  Square,
  Terminal,
  Video,
  X,
  Zap,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { useCurrentAssistant } from "~/hooks/use-current-assistant";
import { ModelList } from "~/components/input/model-list";
import { ReasoningPickerButton } from "~/components/input/reasoning-picker";
import { SearchPickerButton } from "~/components/input/search-picker";
import { McpPickerButton } from "~/components/input/mcp-picker";
import { ExtensionPickerButton } from "~/components/input/extension-picker";
import { useSettingsStore } from "~/stores";
import { Button } from "~/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "~/components/ui/dropdown-menu";
import { Textarea } from "~/components/ui/textarea";
import { resolveFileUrl } from "~/lib/files";
import { cn } from "~/lib/utils";
import api from "~/services/api";
import type { ConversationDto, UIMessagePart, UploadFilesResponseDto } from "~/types";

// 文字量达到该阈值才出现输入框展开/收拢钮（#39/#25）
const EXPAND_INPUT_MIN_CHARS = 120;

export interface ChatInputProps {
  value: string;
  attachments: UIMessagePart[];
  suggestions?: string[];
  conversation?: ConversationDto | null;
  ready?: boolean;
  disabled?: boolean;
  isGenerating?: boolean;
  isEditing?: boolean;
  onValueChange: (value: string) => void;
  onAddParts: (parts: UIMessagePart[]) => void;
  shouldDeleteFileOnRemove?: (part: UIMessagePart) => boolean;
  onRemovePart: (index: number, part: UIMessagePart) => Promise<void> | void;
  onSend: () => Promise<void> | void;
  onStop?: () => Promise<void> | void;
  onCancelEdit?: () => void;
  onSuggestionClick?: (suggestion: string) => void;
  onExportConversation?: (includeReasoning: boolean) => void;
  className?: string;
}

const IMAGE_UPLOAD_ACCEPT = "image/*";

async function detectUploadFile(
  file: globalThis.File,
): Promise<{ allowed: boolean; mimeType: string }> {
  const buffer = await file.slice(0, 4100).arrayBuffer();
  const detected = await fileTypeFromBuffer(buffer);

  // 无法识别 magic bytes → 文本文件 → 允许，强制 text/plain 防止 OS MIME 映射污染（如 .ts → video/mp2t）
  if (!detected) return { allowed: true, mimeType: "text/plain" };

  // 识别为图片 / 视频 / 音频 → 允许，使用 magic bytes 检测到的 MIME
  if (
    detected.mime.startsWith("image/") ||
    detected.mime.startsWith("video/") ||
    detected.mime.startsWith("audio/")
  ) {
    return { allowed: true, mimeType: detected.mime };
  }

  // 允许常见文档格式
  const ALLOWED_DOCUMENT_MIMES = new Set([
    "application/pdf",
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.ms-powerpoint",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
  ]);
  if (ALLOWED_DOCUMENT_MIMES.has(detected.mime)) {
    return { allowed: true, mimeType: detected.mime };
  }

  // 其他可识别的二进制格式（exe、zip 等）→ 拒绝
  return { allowed: false, mimeType: detected.mime };
}

function toMessagePart(file: UploadFilesResponseDto["files"][number]): UIMessagePart {
  if (file.mime.startsWith("image/")) {
    return {
      type: "image",
      url: file.url,
      metadata: { fileId: file.id },
    };
  }

  if (file.mime.startsWith("video/")) {
    return {
      type: "video",
      url: file.url,
      metadata: { fileId: file.id },
    };
  }

  if (file.mime.startsWith("audio/")) {
    return {
      type: "audio",
      url: file.url,
      metadata: { fileId: file.id },
    };
  }

  return {
    type: "document",
    url: file.url,
    fileName: file.fileName,
    mime: file.mime,
    metadata: { fileId: file.id },
  };
}

function partLabel(part: UIMessagePart, t: (key: string) => string): string {
  switch (part.type) {
    case "document":
      return part.fileName;
    case "image":
      return t("chat.attachment_image");
    case "video":
      return t("chat.attachment_video");
    case "audio":
      return t("chat.attachment_audio");
    default:
      return t("chat.attachment_file");
  }
}

function partIcon(part: UIMessagePart) {
  switch (part.type) {
    case "image":
      return <Image className="size-3.5" />;
    case "video":
      return <Video className="size-3.5" />;
    case "audio":
      return <Mic className="size-3.5" />;
    case "document":
      return <File className="size-3.5" />;
    default:
      return <File className="size-3.5" />;
  }
}

function getPartFileId(part: UIMessagePart): number | null {
  const value = part.metadata?.fileId;
  return typeof value === "number" ? value : null;
}

function hasFilesInDataTransfer(dataTransfer: DataTransfer | null): boolean {
  if (!dataTransfer) return false;
  if (dataTransfer.files.length > 0) return true;
  return Array.from(dataTransfer.items).some((item) => item.kind === "file");
}

function ChatInputInner({
  value,
  attachments,
  suggestions = [],
  conversation = null,
  ready = true,
  disabled = false,
  isGenerating = false,
  isEditing = false,
  onValueChange,
  onAddParts,
  shouldDeleteFileOnRemove,
  onRemovePart,
  onSend,
  onStop,
  onCancelEdit,
  onSuggestionClick,
  onExportConversation,
  className,
}: ChatInputProps) {
  const { t } = useTranslation("input");
  const sendOnEnter = useSettingsStore(
    (state) => state.settings?.displaySetting.sendOnEnter ?? true,
  );
  const pasteLongTextAsFile = useSettingsStore(
    (state) => state.settings?.displaySetting.pasteLongTextAsFile ?? false,
  );
  const pasteLongTextThreshold = useSettingsStore(
    (state) => state.settings?.displaySetting.pasteLongTextThreshold ?? 1000,
  );
  const { currentAssistant, settings } = useCurrentAssistant();

  const quickMessages = React.useMemo(() => {
    const ids = currentAssistant?.quickMessageIds;
    const allQuickMessages = settings?.quickMessages ?? [];
    if (!Array.isArray(ids) || ids.length === 0 || allQuickMessages.length === 0) {
      return [] as QuickMessageOption[];
    }
    const idSet = new Set(ids);
    return allQuickMessages
      .filter((qm) => idSet.has(qm.id))
      .map((qm) => ({
        title: qm.title.trim() || t("chat.quick_message_default_title"),
        content: qm.content.trim(),
      }))
      .filter((item): item is QuickMessageOption => item.content.length > 0);
  }, [currentAssistant?.quickMessageIds, settings?.quickMessages, t]);

  const imageInputRef = React.useRef<HTMLInputElement | null>(null);
  const fileInputRef = React.useRef<HTMLInputElement | null>(null);
  const textareaRef = React.useRef<HTMLTextAreaElement | null>(null);
  const [submitting, setSubmitting] = React.useState(false);
  const [uploading, setUploading] = React.useState(false);
  const [uploadMenuOpen, setUploadMenuOpen] = React.useState(false);
  const [mcpMenuOpen, setMcpMenuOpen] = React.useState(false);
  const [extensionMenuOpen, setExtensionMenuOpen] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);
  const [dragActive, setDragActive] = React.useState(false);
  // 长文回看：文字量达阈值出现展开/收拢钮，展开抬高输入框上限（#39/#25）
  const [inputExpanded, setInputExpanded] = React.useState(false);
  const dragDepthRef = React.useRef(0);

  const isEmpty = value.trim().length === 0 && attachments.length === 0;

  const canStop = ready && Boolean(onStop) && isGenerating && !disabled;
  const canSend = ready && !isGenerating && !disabled && !isEmpty;
  const canUpload = ready && !disabled && !isGenerating && !uploading && !submitting;
  const canSwitchModel = ready && !disabled && !isGenerating && !uploading && !submitting;
  const canUseQuickMessage = ready && !disabled && !uploading && !submitting;
  const actionDisabled = submitting || uploading || (!canStop && !canSend);

  React.useEffect(() => {
    if (!canUpload) {
      setUploadMenuOpen(false);
      setDragActive(false);
      dragDepthRef.current = 0;
    }
  }, [canUpload]);

  const uploadFiles = React.useCallback(
    async (fileList: FileList | globalThis.File[] | null) => {
      if (!ready || !fileList || fileList.length === 0) {
        return;
      }

      const allFiles = Array.from(fileList);
      const results = await Promise.all(
        allFiles.map(async (f) => ({ file: f, ...(await detectUploadFile(f)) })),
      );
      const uploadableFiles = results.filter((r) => r.allowed);
      const skippedFiles = results.filter((r) => !r.allowed);

      if (skippedFiles.length > 0) {
        toast.warning(t("chat.unsupported_file_skipped", { count: skippedFiles.length }));
      }

      if (uploadableFiles.length === 0) {
        return;
      }

      const formData = new FormData();
      uploadableFiles.forEach(({ file, mimeType }) => {
        // 用 magic bytes 检测结果覆盖浏览器的 file.type，修正跨平台 MIME 歧义
        const safeFile =
          file.type !== mimeType
            ? new globalThis.File([file], file.name, { type: mimeType })
            : file;
        formData.append("files", safeFile, safeFile.name);
      });

      setUploading(true);
      setError(null);
      try {
        const response = await api.postMultipart<UploadFilesResponseDto>("files/upload", formData);
        const parts = response.files.map(toMessagePart);
        onAddParts(parts);
      } catch (uploadError) {
        const message =
          uploadError instanceof Error ? uploadError.message : t("chat.upload_failed");
        setError(message);
      } finally {
        setUploading(false);
      }
    },
    [onAddParts, ready, t],
  );

  const handlePrimaryAction = React.useCallback(async () => {
    if (actionDisabled) {
      return;
    }

    setSubmitting(true);
    setError(null);

    try {
      if (canStop) {
        await onStop?.();
        return;
      }

      if (canSend) {
        await onSend();
      }
    } catch (submitError) {
      const message = submitError instanceof Error ? submitError.message : t("chat.send_failed");
      setError(message);
    } finally {
      setSubmitting(false);
    }
  }, [actionDisabled, canSend, canStop, onSend, onStop, t]);

  const handleTextChange = React.useCallback(
    (event: React.ChangeEvent<HTMLTextAreaElement>) => {
      onValueChange(event.target.value);
      if (error) {
        setError(null);
      }
    },
    [error, onValueChange],
  );

  const handleQuickMessageSelect = React.useCallback(
    (content: string) => {
      if (!canUseQuickMessage || !content) {
        return;
      }

      const needLineBreak = value.length > 0 && !value.endsWith("\n");
      onValueChange(`${value}${needLineBreak ? "\n" : ""}${content}`);
      if (error) {
        setError(null);
      }
      textareaRef.current?.focus();
    },
    [canUseQuickMessage, error, onValueChange, value],
  );

  const handleSuggestionSelect = React.useCallback(
    (suggestion: string) => {
      if (!canUseQuickMessage || !suggestion) {
        return;
      }

      onSuggestionClick?.(suggestion);
      if (error) {
        setError(null);
      }
      textareaRef.current?.focus();
    },
    [canUseQuickMessage, error, onSuggestionClick],
  );

  const handleKeyDown = React.useCallback(
    (event: React.KeyboardEvent<HTMLTextAreaElement>) => {
      if (event.key !== "Enter") return;
      if (isGenerating) return;
      if (event.nativeEvent.isComposing) return;

      // 镜像逻辑：
      // sendOnEnter = true: Enter 发送，Shift+Enter 换行
      // sendOnEnter = false: Shift+Enter 发送，Enter 换行
      const shouldSend = sendOnEnter ? !event.shiftKey : event.shiftKey;
      if (!shouldSend) return;

      event.preventDefault();
      void handlePrimaryAction();
    },
    [handlePrimaryAction, isGenerating, sendOnEnter],
  );

  const handleUploadInputChange = React.useCallback(
    async (event: React.ChangeEvent<HTMLInputElement>) => {
      await uploadFiles(event.target.files);
      event.currentTarget.value = "";
    },
    [uploadFiles],
  );

  const handlePaste = React.useCallback(
    async (event: React.ClipboardEvent<HTMLTextAreaElement>) => {
      if (!canUpload) return;

      // 粘贴长文本自动转换为文件
      if (pasteLongTextAsFile) {
        const text = event.clipboardData.getData("text/plain");
        if (text.length > pasteLongTextThreshold) {
          event.preventDefault();
          const file = new globalThis.File([text], "pasted_text.txt", {
            type: "text/plain",
          });
          toast.info(t("chat.long_text_as_file"));
          void uploadFiles([file]);
          return;
        }
      }

      const files = Array.from(event.clipboardData.items)
        .filter((item) => item.kind === "file")
        .map((item) => item.getAsFile())
        .filter((file): file is globalThis.File => file !== null);

      if (files.length === 0) {
        return;
      }

      event.preventDefault();
      void uploadFiles(files);
    },
    [canUpload, pasteLongTextAsFile, pasteLongTextThreshold, t, uploadFiles],
  );

  const handleDragEnter = React.useCallback(
    (event: React.DragEvent<HTMLDivElement>) => {
      if (!canUpload || !hasFilesInDataTransfer(event.dataTransfer)) return;
      event.preventDefault();
      event.stopPropagation();
      dragDepthRef.current += 1;
      setDragActive(true);
    },
    [canUpload],
  );

  const handleDragOver = React.useCallback(
    (event: React.DragEvent<HTMLDivElement>) => {
      if (!canUpload || !hasFilesInDataTransfer(event.dataTransfer)) return;
      event.preventDefault();
      event.stopPropagation();
      event.dataTransfer.dropEffect = "copy";
      if (!dragActive) {
        setDragActive(true);
      }
    },
    [canUpload, dragActive],
  );

  const handleDragLeave = React.useCallback((event: React.DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
    if (dragDepthRef.current === 0) {
      setDragActive(false);
    }
  }, []);

  const handleDrop = React.useCallback(
    async (event: React.DragEvent<HTMLDivElement>) => {
      if (!hasFilesInDataTransfer(event.dataTransfer)) return;
      event.preventDefault();
      event.stopPropagation();
      dragDepthRef.current = 0;
      setDragActive(false);
      if (!canUpload) return;
      await uploadFiles(event.dataTransfer.files);
    },
    [canUpload, uploadFiles],
  );

  const sendHint = sendOnEnter ? t("chat.send_hint_enter") : t("chat.send_hint_newline");
  const placeholder = ready ? t("chat.placeholder_ready") : t("chat.placeholder_not_ready");

  // 发送/停止按钮：桌面端渲染在工具行最右，移动端渲染在输入框上方最右（两处同一实现）
  const renderSendButton = (extraClassName?: string) => (
    <Button
      aria-label={canStop ? "停止生成" : "发送消息"}
      title={sendHint}
      onClick={() => {
        void handlePrimaryAction();
      }}
      disabled={actionDisabled}
      size="icon"
      className={cn(
        "size-9 shrink-0 rounded-[3px]",
        isGenerating && !submitting
          ? "bg-destructive text-destructive-foreground hover:bg-destructive/90"
          : "bg-primary text-primary-foreground hover:bg-primary/90",
        extraClassName,
      )}
    >
      {submitting || uploading ? (
        <LoaderCircle className="size-4 animate-spin" />
      ) : isGenerating ? (
        <Square className="size-4" />
      ) : (
        <ArrowUp className="size-4" />
      )}
    </Button>
  );

  return (
    <div
      className={cn(
        // 纯实底：此前 /60 半透明 + 毛玻璃在浅色主题下会透出/混出与主页不同的底色
        "bg-background",
        className,
      )}
    >
      <div className="mx-auto w-full max-w-3xl px-4 py-4">
        <div
          className={cn(
            "relative flex flex-col gap-1",
            dragActive && "rounded-2xl ring-2 ring-primary/30",
          )}
          onDragEnter={handleDragEnter}
          onDragOver={handleDragOver}
          onDragLeave={handleDragLeave}
          onDrop={(event) => {
            void handleDrop(event);
          }}
        >
          {dragActive ? (
            <div className="pointer-events-none absolute inset-0 z-20 flex items-center justify-center rounded-3xl border-2 border-dashed border-primary/50 bg-background/80 px-4 text-center text-sm font-medium text-primary">
              {t("chat.drop_to_upload")}
            </div>
          ) : null}
          {isEditing ? (
            <div className="flex items-center justify-between rounded-xl border border-primary/30 bg-primary/5 px-3 py-2 text-xs">
              <span className="text-primary">{t("chat.editing_tip")}</span>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="h-6 px-2 text-xs"
                onClick={onCancelEdit}
                disabled={submitting || uploading}
              >
                {t("chat.cancel_edit")}
              </Button>
            </div>
          ) : null}

          {suggestions.length > 0 ? (
            <div className="flex gap-2 overflow-x-auto rounded-lg px-1 py-1">
              {suggestions.map((suggestion, index) => (
                <button
                  key={`${suggestion}-${index}`}
                  type="button"
                  disabled={!canUseQuickMessage}
                  className={cn(
                    "shrink-0 rounded-lg border bg-background px-3 py-1 text-xs text-foreground transition-colors hover:bg-muted disabled:cursor-not-allowed disabled:opacity-50",
                  )}
                  onClick={() => {
                    handleSuggestionSelect(suggestion);
                  }}
                >
                  {suggestion}
                </button>
              ))}
            </div>
          ) : null}

          {attachments.length > 0 ? (
            <div className="flex flex-wrap gap-2 px-2 pt-1">
              {attachments.map((part, index) => {
                const key = `${part.type}-${index}`;
                return (
                  <div
                    key={key}
                    className="group inline-flex max-w-[220px] items-center gap-1 rounded-full border bg-background/80 px-2 py-1 text-xs"
                  >
                    {part.type === "image" ? (
                      <img
                        alt="upload"
                        className="size-5 rounded object-cover"
                        src={resolveFileUrl(part.url)}
                      />
                    ) : (
                      partIcon(part)
                    )}
                    <span className="truncate">{partLabel(part, t)}</span>
                    <button
                      className="rounded p-0.5 text-muted-foreground hover:bg-muted hover:text-foreground"
                      onClick={async () => {
                        if (!ready || disabled || isGenerating || submitting) return;

                        const fileId = getPartFileId(part);
                        if (fileId != null && (shouldDeleteFileOnRemove?.(part) ?? true)) {
                          try {
                            await api.delete<{ status: string }>(`files/${fileId}`);
                          } catch (deleteError) {
                            const message =
                              deleteError instanceof Error
                                ? deleteError.message
                                : t("chat.delete_attachment_failed");
                            setError(message);
                            return;
                          }
                        }

                        await onRemovePart(index, part);
                      }}
                      type="button"
                    >
                      <X className="size-3" />
                    </button>
                  </div>
                );
              })}
            </div>
          ) : null}

          <div className="relative border-b border-[color:var(--lw-input-line)] transition-colors focus-within:border-primary">
            <Textarea
              ref={textareaRef}
              value={value}
              onChange={handleTextChange}
              onKeyDown={handleKeyDown}
              onPaste={(event) => {
                void handlePaste(event);
              }}
              placeholder={placeholder}
              disabled={!ready || disabled}
              className={cn(
                // 移动端去固定高（原 mob:h-11 把框锁死只能内滚），随 field-sizing 长高；
                // 未展开设上限防遮满屏，展开后抬到 60vh 方便回看长文（#39/#25）
                "min-h-[64px] resize-none border-0 bg-transparent dark:bg-transparent p-2 text-sm shadow-none focus-visible:ring-0 mob:min-h-11 mob:pt-3 mob:pr-11 transition-[max-height] duration-300 ease-out",
                inputExpanded ? "max-h-[60vh]" : "max-h-[200px] mob:max-h-[32vh]",
              )}
              rows={2}
            />
            {/* 移动端：发送按钮悬在输入区右下角（略离横线，与占位文字同高）；输入区压矮一档 */}
            <div className="absolute right-1 bottom-1.5 desk:hidden">{renderSendButton()}</div>
          </div>
          <div className="flex min-w-0 items-center gap-1">
            {/* 高频工具靠左，与模型/加号/发送同一行 */}
            <div className="flex shrink-0 items-center gap-0.5">
              <SearchPickerButton disabled={!canSwitchModel} conversation={conversation} />
              <QuickMessageButton
                quickMessages={quickMessages}
                disabled={!canUseQuickMessage}
                onSelect={handleQuickMessageSelect}
              />
            </div>
            <div className="min-w-0 flex-1" />
            {value.length >= EXPAND_INPUT_MIN_CHARS ? (
              <Button
                variant="ghost"
                size="icon"
                className="size-8 rounded-[3px] text-muted-foreground hover:text-foreground mob:size-10"
                onClick={() => setInputExpanded((expanded) => !expanded)}
                title={
                  inputExpanded
                    ? t("chat.collapse_input")
                    : t("chat.expand_input")
                }
                aria-label={
                  inputExpanded
                    ? t("chat.collapse_input")
                    : t("chat.expand_input")
                }
              >
                {inputExpanded ? (
                  <Minimize2 className="size-4 mob:size-5" />
                ) : (
                  <Maximize2 className="size-4 mob:size-5" />
                )}
              </Button>
            ) : null}
            <ModelList
              disabled={!canSwitchModel}
              className="max-w-[120px] sm:max-w-56"
              conversation={conversation}
            />
            <DropdownMenu open={uploadMenuOpen} onOpenChange={setUploadMenuOpen}>
              <input
                ref={fileInputRef}
                className="hidden"
                multiple
                onChange={handleUploadInputChange}
                type="file"
              />
              <input
                ref={imageInputRef}
                accept={IMAGE_UPLOAD_ACCEPT}
                className="hidden"
                multiple
                onChange={handleUploadInputChange}
                type="file"
              />
              <DropdownMenuTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  disabled={!canUpload}
                  className="size-8 rounded-[3px] text-muted-foreground hover:text-foreground mob:size-10"
                >
                  <Plus
                    className={cn(
                      "size-4 transition-transform mob:size-5",
                      uploadMenuOpen && "rotate-45",
                    )}
                  />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent className="min-w-36 mob:min-w-44" side="top" align="start">
                <DropdownMenuItem
                  className="mob:min-h-11 mob:text-base"
                  onClick={() => {
                    imageInputRef.current?.click();
                  }}
                >
                  <Image className="size-4" />
                  {t("chat.upload_image")}
                </DropdownMenuItem>
                <DropdownMenuItem
                  className="mob:min-h-11 mob:text-base"
                  onClick={() => {
                    fileInputRef.current?.click();
                  }}
                >
                  <File className="size-4" />
                  {t("chat.upload_document")}
                </DropdownMenuItem>
                {onExportConversation && (
                  <DropdownMenuItem
                    className="mob:min-h-11 mob:text-base"
                    onClick={() => {
                      onExportConversation(false);
                    }}
                  >
                    <FileDown className="size-4" />
                    {t("chat.export_conversation")}
                  </DropdownMenuItem>
                )}
                {onExportConversation && (
                  <DropdownMenuItem
                    className="mob:min-h-11 mob:text-base"
                    onClick={() => {
                      onExportConversation(true);
                    }}
                  >
                    <FileDown className="size-4" />
                    {t("chat.export_conversation_with_reasoning")}
                  </DropdownMenuItem>
                )}
                <DropdownMenuSeparator />
                <DropdownMenuItem
                  className="mob:min-h-11 mob:text-base"
                  onSelect={(event) => {
                    event.preventDefault();
                    setUploadMenuOpen(false);
                    setMcpMenuOpen(true);
                  }}
                >
                  <Terminal className="size-4" />
                  {t("mcp.title")}
                </DropdownMenuItem>
                <DropdownMenuItem
                  className="mob:min-h-11 mob:text-base"
                  onSelect={() => {
                    setUploadMenuOpen(false);
                    setExtensionMenuOpen(true);
                  }}
                >
                  <PackageIcon className="size-4" />
                  {t("injection.title")}
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
            {/* 加号菜单的隐形锚点：面板从加号位置弹出 */}
            <McpPickerButton
              disabled={!canSwitchModel}
              conversation={conversation}
              hideTrigger
              open={mcpMenuOpen}
              onOpenChange={setMcpMenuOpen}
            />
            <ExtensionPickerButton
              conversation={conversation}
              disabled={!canSwitchModel}
              hideTrigger
              open={extensionMenuOpen}
              onOpenChange={setExtensionMenuOpen}
            />
            <ReasoningPickerButton disabled={!canSwitchModel} conversation={conversation} />
            {/* 桌面端发送在工具行最右；移动端它已挪到输入框上方，这里隐藏 */}
            {renderSendButton("hidden desk:inline-flex")}
          </div>
        </div>
        <p className="sr-only">{sendHint}</p>
        {error ? <p className="mt-1 text-center text-xs text-destructive">{error}</p> : null}
      </div>
    </div>
  );
}

export const ChatInput = React.memo(ChatInputInner);
ChatInput.displayName = "ChatInput";

type QuickMessageOption = {
  title: string;
  content: string;
};

interface QuickMessageButtonProps {
  quickMessages: QuickMessageOption[];
  disabled?: boolean;
  onSelect: (content: string) => void;
}

function QuickMessageButton({
  quickMessages,
  disabled = false,
  onSelect,
}: QuickMessageButtonProps) {
  if (quickMessages.length === 0) {
    return null;
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          disabled={disabled}
          className="size-8 rounded-[3px] text-muted-foreground hover:text-foreground"
        >
          <Zap className="size-4" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        className="w-[min(92vw,20rem)] max-h-64 overflow-y-auto"
        side="top"
        align="start"
      >
        {quickMessages.map((quickMessage, index) => {
          const key = `${quickMessage.title}-${index}`;
          return (
            <DropdownMenuItem
              key={key}
              className="items-start"
              onClick={() => {
                onSelect(quickMessage.content);
              }}
            >
              <div className="min-w-0">
                <div className="truncate text-sm font-medium">{quickMessage.title}</div>
                <div className="text-muted-foreground mt-0.5 line-clamp-2 text-xs">
                  {quickMessage.content}
                </div>
              </div>
            </DropdownMenuItem>
          );
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
