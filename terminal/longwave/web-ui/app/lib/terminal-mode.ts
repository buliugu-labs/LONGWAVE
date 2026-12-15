import * as React from "react";
import { useNavigate } from "react-router";

import { useSettingsStore } from "~/stores";

/** LW 终端模式判定：settings 顶层 stationConfig.enabled（保存后重启生效；未启用 = ONLY 模式） */
export function useTerminalMode(): boolean {
  const settings = useSettingsStore((state) => state.settings);
  return Boolean((settings?.stationConfig as { enabled?: boolean } | undefined)?.enabled);
}

/**
 * 终端模式下模型相关页面暂且停用（已知问题 移动端#19 / 桌面#11：模型与算力改由电台提供，
 * 本地模型页先藏掉、之后再做决定）。直接落到这些页面时重定向回设置宫格。
 * 只注册重定向 effect，不改页面自身的 hook 调用顺序。
 */
export function useTerminalModeGuard(): void {
  const terminalMode = useTerminalMode();
  const navigate = useNavigate();
  React.useEffect(() => {
    if (terminalMode) navigate("/settings", { replace: true });
  }, [terminalMode, navigate]);
}
