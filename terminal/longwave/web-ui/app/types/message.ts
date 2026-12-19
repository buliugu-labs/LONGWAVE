import type { MessageRole, TokenUsage } from "./core";
import type { UIMessageAnnotation } from "./annotations";
import type { UIMessagePart } from "./parts";

/**
 * 消息上保存的模型名称快照，模型被删除后用它显示来源
 * @see ai/src/main/java/me/rerere/ai/ui/Message.kt - ModelSnapshot
 */
export interface ModelSnapshot {
  modelId: string;
  displayName: string;
}

/**
 * #29：脱管 job 元数据（station 模式写入；Rust `UIMessage.metadata` 对齐）
 */
export interface MessageMetadata {
  /** 电台脱管 job id（lwjob_…） */
  jobId?: string;
  /** 当前 step 起始 part 数（resume 折叠保留前序 parts 用） */
  partsFrom?: number;
  /** resume 终态原因（cancelled/job_aborted/upstream_error/job_not_found…）——在则消息处于「已中断」终态 */
  resumeFailed?: string;
}

/**
 * UI Message
 * @see ai/src/main/java/me/rerere/ai/ui/Message.kt - UIMessage
 */
export interface UIMessage {
  id: string;
  role: MessageRole;
  parts: UIMessagePart[];
  annotations: UIMessageAnnotation[];
  createdAt: string;
  finishedAt?: string | null;
  modelId?: string | null;
  modelSnapshot?: ModelSnapshot | null;
  usage?: TokenUsage | null;
  /** 模型实际生成耗时（毫秒），不含首 token 延迟、工具执行和审批等待 */
  generationTimeMs?: number | null;
  /** 最后一次请求自己的 usage；usage 是多步工具调用的累计值 */
  lastUsage?: TokenUsage | null;
  /** 这条消息累计请求了多少次模型 */
  stepCount?: number | null;
  translation?: string | null;
  isContextCheckpoint?: boolean;
  /** #29：脱管 job 元数据（仅 station 模式；旧消息无此字段） */
  metadata?: MessageMetadata | null;
}
