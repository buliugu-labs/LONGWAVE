/**
 * Display settings
 * @see app/src/main/java/me/rerere/rikkahub/data/datastore/Settings.kt - DisplaySetting
 */
export interface DisplaySetting {
  userNickname: string;
  userAvatar?: AssistantAvatar;
  showUserAvatar: boolean;
  showModelIcon?: boolean;
  showModelName: boolean;
  showTokenUsage: boolean;
  showThinkingContent: boolean;
  autoCloseThinking: boolean;
  codeBlockAutoWrap: boolean;
  codeBlockAutoCollapse: boolean;
  showLineNumbers: boolean;
  sendOnEnter: boolean;
  enableAutoScroll: boolean;
  fontSizeRatio: number;
  /** 全局基准字重（300 细 / 400 标准 / 500 中等 / 600 粗），缺省 400 */
  fontWeight?: number;
  pasteLongTextAsFile: boolean;
  pasteLongTextThreshold: number;
  [key: string]: unknown;
}

export interface AssistantTag {
  id: string;
  name: string;
}

export interface AssistantAvatar {
  type?: string;
  content?: string;
  url?: string;
  [key: string]: unknown;
}

export interface AssistantQuickMessage {
  title: string;
  content: string;
}

export interface QuickMessage {
  id: string;
  title: string;
  content: string;
}

export interface ModeInjectionProfile {
  id: string;
  name: string;
  enabled?: boolean;
  [key: string]: unknown;
}

export interface LorebookProfile {
  id: string;
  name: string;
  description?: string;
  enabled?: boolean;
  [key: string]: unknown;
}

export interface AssistantRegex {
  id: string;
  name?: string;
  enabled?: boolean;
  findRegex?: string;
  replaceString?: string;
  affectingScope?: string[];
  visualOnly?: boolean;
  [key: string]: unknown;
}

export interface AssistantProfile {
  id: string;
  chatModelId?: string | null;
  reasoningLevel?: string | null;
  enableWebSearch?: boolean;
  mcpServers?: string[];
  modeInjectionIds?: string[];
  lorebookIds?: string[];
  allowConversationSystemPrompt?: boolean;
  name: string;
  avatar?: AssistantAvatar;
  useAssistantAvatar?: boolean;
  tags: string[];
  quickMessageIds?: string[];
  systemPrompt?: string;
  messageTemplate?: string;
  temperature?: number | null;
  topP?: number | null;
  maxTokens?: number | null;
  contextMessageLimit?: number;
  streamOutput?: boolean;
  enableMemory?: boolean;
  useGlobalMemory?: boolean;
  autoConsolidateMemory?: boolean;
  enableRecentChatsReference?: boolean;
  regexes?: AssistantRegex[];
  localTools?: string[];
  enabledSkills?: string[];
  [key: string]: unknown;
}

export interface McpToolOption {
  enable: boolean;
  name: string;
  description?: string | null;
  needsApproval?: boolean;
  [key: string]: unknown;
}

export interface McpCommonOptions {
  enable: boolean;
  name: string;
  tools: McpToolOption[];
  [key: string]: unknown;
}

export interface McpServerConfig {
  id: string;
  type?: string;
  commonOptions: McpCommonOptions;
  [key: string]: unknown;
}

export type ModelType = "CHAT" | "IMAGE" | "EMBEDDING";
export type ModelModality = "TEXT" | "IMAGE";
export type ModelAbility = "TOOL" | "REASONING";

export interface BuiltInTool {
  type?: string;
  [key: string]: unknown;
}

export interface ProviderModel {
  id: string;
  modelId: string;
  displayName: string;
  type: ModelType;
  inputModalities?: ModelModality[];
  outputModalities?: ModelModality[];
  abilities?: ModelAbility[];
  tools?: BuiltInTool[];
  [key: string]: unknown;
}

export interface ProviderProfile {
  id: string;
  enabled: boolean;
  name: string;
  models: ProviderModel[];
  /** S4 电台镜像标记：provider 由电台管理，终端只读展示 */
  lwStation?: boolean;
  [key: string]: unknown;
}

export interface SearchServiceOption {
  id: string;
  type?: string;
  [key: string]: unknown;
}

export interface SearchCommonOptions {
  resultSize: number;
  [key: string]: unknown;
}

export interface CustomTheme {
  id: string;
  name: string;
  primaryColorArgb: number;
  secondaryColorArgb?: number | null;
  tertiaryColorArgb?: number | null;
}

export interface NetworkSetting {
  userAgent: string;
  proxyUrl: string;
  proxyUsername: string;
  proxyPassword: string;
  enableAutoRetry: boolean;
  [key: string]: unknown;
}

export interface BackupItemConfig {
  url?: string;
  username?: string;
  password?: string;
  path?: string;
  endpoint?: string;
  accessKeyId?: string;
  secretAccessKey?: string;
  bucket?: string;
  region?: string;
  pathStyle?: boolean;
  liveSyncEnabled?: boolean;
  items?: string[];
  [key: string]: unknown;
}

export interface BackupReminderConfig {
  enabled: boolean;
  intervalDays: number;
  lastBackupTime: number;
}

export interface TtsProviderProfile {
  id: string;
  name: string;
  type?: string;
  [key: string]: unknown;
}

export interface AsrProviderProfile {
  id: string;
  name: string;
  type?: string;
  [key: string]: unknown;
}

/**
 * App settings (streamed via SSE)
 * @see app/src/main/java/me/rerere/rikkahub/data/datastore/Settings.kt - Settings
 */
export interface Settings {
  dynamicColor: boolean;
  themeId: string;
  customThemes?: CustomTheme[];
  developerMode: boolean;
  displaySetting: DisplaySetting;
  networkSetting?: NetworkSetting;
  favoriteModels: string[];
  chatModelId: string;
  fastModelId?: string;
  memoryModelId?: string | null;
  imageGenerationModelId?: string;
  translateModeId?: string;
  ocrModelId?: string;
  fastModelReasoningLevel?: string;
  memoryModelReasoningLevel?: string;
  enableAutoTitle?: boolean;
  enableSuggestion?: boolean;
  titlePrompt?: string;
  suggestionPrompt?: string;
  translatePrompt?: string;
  ocrPrompt?: string;
  translateThinkingBudget?: number;
  assistantId: string;
  providers: ProviderProfile[];
  assistants: AssistantProfile[];
  assistantTags: AssistantTag[];
  modeInjections?: ModeInjectionProfile[];
  lorebooks?: LorebookProfile[];
  mcpServers: McpServerConfig[];
  searchServices: SearchServiceOption[];
  searchCommonOptions?: SearchCommonOptions;
  quickMessages?: QuickMessage[];
  searchServiceSelected: number;
  ttsProviders?: TtsProviderProfile[];
  selectedTTSProviderId?: string;
  defaultTTSPlaybackSpeed?: number;
  asrProviders?: AsrProviderProfile[];
  selectedASRProviderId?: string | null;
  webDavConfig?: BackupItemConfig;
  s3Config?: BackupItemConfig;
  backupReminderConfig?: BackupReminderConfig;
  /** Windows 桌面端：点击窗口关闭按钮时的行为（ASK 询问 / QUIT 退出 / TRAY 驻留托盘） */
  desktopCloseBehavior?: "ASK" | "QUIT" | "TRAY";
  /** Windows 桌面端：明暗模式镜像（web-ui 主题页写入，原生对话框据此跟随当前主题）。SYSTEM 跟随 Windows 系统 */
  desktopThemeMode?: "SYSTEM" | "LIGHT" | "DARK";
  [key: string]: unknown;
}
