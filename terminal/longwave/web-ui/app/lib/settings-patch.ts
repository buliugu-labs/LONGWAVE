import api, { ApiError } from "~/services/api";

/**
 * 通用设置补丁：按顶层 key 合并进后端 Settings（providers/assistants 除外，
 * 它们有各自的专用端点）。保存后服务端 SSE 推回全量快照，页面自动刷新。
 */
export async function patchSettings(fields: Record<string, unknown>): Promise<void> {
  await api.post("settings/patch", fields);
}

export function patchErrorMessage(error: unknown, fallback: string): string {
  if (error instanceof ApiError) return error.message;
  return fallback;
}
