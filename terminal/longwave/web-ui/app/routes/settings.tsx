import * as React from "react";

import {
  ArrowLeft,
  Bot,
  ChevronDown,
  Database,
  Globe,
  Info,
  Mic,
  Palette,
  Radio,
  Server,
  Settings2,
  SlidersHorizontal,
} from "lucide-react";
import { Link, useNavigate } from "react-router";
import { useTranslation } from "react-i18next";
import { AnimatePresence, motion } from "motion/react";

import { Button } from "~/components/ui/button";
import { useTerminalMode } from "~/lib/terminal-mode";
import { cn } from "~/lib/utils";
import {
  openSettingsZoom,
  closeSettingsZoom,
  armZoomShrink,
  useZoomClosing,
  ZOOM_BLOCK_COLOR,
} from "~/lib/settings-zoom";

export function meta() {
  return [{ title: "Longwave Settings" }];
}

type CategoryKey = "account" | "models" | "assistants" | "data" | "general";

type SettingsEntry = {
  to: string;
  icon: React.ComponentType<{ className?: string }>;
  titleKey: string;
  descKey: string;
  /** 该条目显示终端模式启用状态徽标 */
  statusBadge?: boolean;
};

/** 左栏栏目（account 常驻，未启用终端模式时条目上标"未启用"） */
const CATEGORIES: Array<{ key: CategoryKey; titleKey: string }> = [
  { key: "account", titleKey: "settings_page.category_account" },
  { key: "models", titleKey: "settings_page.category_models" },
  { key: "assistants", titleKey: "settings_page.category_assistants" },
  { key: "data", titleKey: "settings_page.category_data" },
  { key: "general", titleKey: "settings_page.category_general" },
];

/** 每个栏目一种颜色：红 / 青 / 蓝 / 橙 / 品红（沿用品牌三色再补两色） */
const CATEGORY_COLORS = ["#ff3b3a", "#00cc94", "#3b82f6", "#fe6400", "#cc00c0"];

/** 终端模式下暂且停用的模型页（已知问题 移动端#19 / 桌面#11：模型与算力由电台提供，先隐藏） */
const TERMINAL_HIDDEN_ENTRIES: ReadonlySet<string> = new Set([
  "/settings/providers",
  "/settings/models",
]);

/**
 * 指标条里藏着的整条彩色带：每个栏目占一段，段内 80% 是纯色、
 * 段间 20% 平滑过渡。滑条移动时靠内外两层弹簧的相位差让它"流光溢彩"，
 * 落定后窗口恰好罩住目标栏目那一格，只露出那一格的颜色。
 */
const CATEGORY_STRIP_GRADIENT = `linear-gradient(180deg, ${CATEGORY_COLORS.map(
  (color, i) =>
    `${color} ${((i + 0.1) * 100) / CATEGORY_COLORS.length}%, ${color} ${((i + 0.9) * 100) / CATEGORY_COLORS.length}%`,
).join(", ")})`;

/** 右栏：当前栏目下的条目 */
const ENTRIES: Record<CategoryKey, SettingsEntry[]> = {
  account: [
    {
      to: "/settings/account",
      icon: Radio,
      titleKey: "settings_page.entry_account",
      descKey: "settings_page.entry_account_desc",
      statusBadge: true,
    },
  ],
  models: [
    {
      to: "/settings/providers",
      icon: Server,
      titleKey: "settings_page.entry_providers",
      descKey: "settings_page.entry_providers_desc",
    },
    {
      to: "/settings/models",
      icon: SlidersHorizontal,
      titleKey: "settings_page.entry_models",
      descKey: "settings_page.entry_models_desc",
    },
    {
      to: "/settings/search",
      icon: Globe,
      titleKey: "settings_page.entry_search",
      descKey: "settings_page.entry_search_desc",
    },
    {
      to: "/settings/speech",
      icon: Mic,
      titleKey: "settings_page.entry_speech",
      descKey: "settings_page.entry_speech_desc",
    },
  ],
  assistants: [
    {
      to: "/settings/assistants",
      icon: Bot,
      titleKey: "settings_page.entry_assistants",
      descKey: "settings_page.entry_assistants_desc",
    },
  ],
  data: [
    {
      to: "/settings/backup",
      icon: Database,
      titleKey: "settings_page.entry_backup",
      descKey: "settings_page.entry_backup_desc",
    },
  ],
  general: [
    {
      to: "/settings/theme",
      icon: Palette,
      titleKey: "settings_page.entry_theme",
      descKey: "settings_page.entry_theme_desc",
    },
    {
      to: "/settings/prefs",
      icon: Settings2,
      titleKey: "settings_page.entry_prefs",
      descKey: "settings_page.entry_prefs_desc",
    },
    {
      to: "/settings/about",
      icon: Info,
      titleKey: "settings_page.entry_about",
      descKey: "settings_page.entry_about_desc",
    },
  ],
};

/** 上次离开设置宫格时选中的栏目（返回键缩回动画的落点要跟着它，不能被重置成默认栏） */
let rememberedActiveKey: CategoryKey = "models";

// 移动端手风琴折叠状态的持久化（localStorage，语言/主题同款模式）：
// 组件随路由卸载重挂、应用重启后都恢复上次的收起集合；桌面端没有手风琴，不参与
const COLLAPSED_STORAGE_KEY = "settings-collapsed";

function readCollapsedKeys(): CategoryKey[] {
  if (typeof window === "undefined") return [];
  try {
    const parsed: unknown = JSON.parse(window.localStorage.getItem(COLLAPSED_STORAGE_KEY) ?? "[]");
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((key): key is CategoryKey =>
      CATEGORIES.some((category) => category.key === key),
    );
  } catch {
    return [];
  }
}

function writeCollapsedKeys(keys: CategoryKey[]) {
  try {
    window.localStorage.setItem(COLLAPSED_STORAGE_KEY, JSON.stringify(keys));
  } catch {
    // 存储写不进（隐私模式等）就算了，只丢持久化不丢功能
  }
}

export default function SettingsPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  // LW 终端模式判定：settings 顶层 stationConfig.enabled（重启生效；未启用 = ONLY 模式）
  const terminalMode = useTerminalMode();

  const [activeKey, setActiveKey] = React.useState<CategoryKey>(rememberedActiveKey);
  // 移动端手风琴收起的栏目集合；空集 = 全部展开（默认）；从 localStorage 恢复上次收起状态
  const [collapsedKeys, setCollapsedKeys] = React.useState<CategoryKey[]>(readCollapsedKeys);
  const active = CATEGORIES.some((category) => category.key === activeKey)
    ? activeKey
    : CATEGORIES[0].key;
  const activeIndex = CATEGORIES.findIndex((category) => category.key === active);
  // 终端模式下把「提供商与模型」「模型设置」两个入口藏掉（其余条目不受影响）
  const visibleEntries = (key: CategoryKey) => {
    const list = ENTRIES[key] ?? [];
    return terminalMode ? list.filter((entry) => !TERMINAL_HIDDEN_ENTRIES.has(entry.to)) : list;
  };
  const entries = visibleEntries(active);

  // 右栏切换方向：往下选 = 旧内容向上退、新内容从下方进；往上选反之
  const [direction, setDirection] = React.useState(1);
  const selectCategory = (key: CategoryKey) => {
    const to = CATEGORIES.findIndex((category) => category.key === key);
    rememberedActiveKey = key;
    setDirection(to >= activeIndex ? 1 : -1);
    setActiveKey(key);
  };

  const panelVariants = React.useMemo(
    () => ({
      enter: (d: number) => ({ y: d * 36, opacity: 0 }),
      center: { y: 0, opacity: 1 },
      exit: (d: number) => ({ y: d * -36, opacity: 0 }),
    }),
    [],
  );

  // 指标条：单例覆盖在左栏上，位置/高度跟随选中按钮；色带窗口罩住哪格就露哪色
  const navRef = React.useRef<HTMLElement>(null);
  const buttonRefs = React.useRef<Array<HTMLButtonElement | null>>([]);
  const [markerBox, setMarkerBox] = React.useState<{ top: number; height: number } | null>(null);

  React.useLayoutEffect(() => {
    const el = buttonRefs.current[activeIndex];
    if (el) setMarkerBox({ top: el.offsetTop, height: el.offsetHeight });
  }, [activeIndex]);

  // 条目打开转场：桌面右栏与移动端手风琴行共用——拿图标屏幕矩形，色块放大盖屏再切入子页
  const openEntry = (entry: SettingsEntry) => (event: React.MouseEvent<HTMLAnchorElement>) => {
    event.preventDefault();
    const icon = (event.currentTarget as HTMLElement).querySelector<HTMLElement>(
      "[data-zoom-icon]",
    );
    const rect = icon?.getBoundingClientRect();
    if (!rect) {
      navigate(entry.to);
      return;
    }
    openSettingsZoom(
      { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
      ZOOM_BLOCK_COLOR,
      entry.icon,
      entry.to,
      navigate,
      "/settings", // 子页返回动画回宫格
    );
  };

  // 返回主页动画飞行中（session.from = "/settings"）：本宫格是源页，先整版缩小淡出等灰块升起
  const zoomClosing = useZoomClosing("/settings");

  // 返回动画飞行中本页作为目标页（重）挂载：实测落点图标当前矩形并发射缩回段。
  // 这样即使打开后用户调过窗口大小，灰块也精确缩回当前真实的图标位置。
  React.useLayoutEffect(() => {
    armZoomShrink();
  });

  return (
    <div className="mx-auto min-h-svh w-full max-w-5xl px-4 py-6 desk:px-10 desk:py-8">
      <motion.div
        style={{ transformOrigin: "50% 40%" }}
        animate={zoomClosing ? { opacity: 0, scale: 0.8 } : { opacity: 1, scale: 1 }}
        transition={
          zoomClosing
            ? { duration: 0.14, ease: [0.5, 1, 0.89, 1] }
            : { duration: 0.28, ease: [0.32, 0.72, 0, 1] }
        }
      >
        <div className="mb-2 flex items-center gap-2">
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={t("settings_page.back")}
            onClick={() => {
              // 返回主页：有打开记录就走缩放倒放（目的地取自 origin.backTo），否则裸导航
              if (closeSettingsZoom(navigate, "/settings")) return;
              navigate("/");
            }}
          >
            <ArrowLeft className="size-4" />
          </Button>
        </div>

        <h1 className="longwave-settings-title">SETTINGS</h1>

        <div className="mt-12 flex gap-20 mob:hidden">
          {/* 左栏：栏目 */}
          <nav ref={navRef} className="relative flex w-44 shrink-0 flex-col gap-4">
            {CATEGORIES.map((category, index) => {
              const selected = category.key === active;
              return (
                <button
                  key={category.key}
                  ref={(el) => {
                    buttonRefs.current[index] = el;
                  }}
                  type="button"
                  onClick={() => selectCategory(category.key)}
                  className={
                    selected
                      ? "pl-3 text-left text-base text-foreground"
                      : "pl-3 text-left text-base text-muted-foreground transition-colors hover:text-foreground"
                  }
                >
                  {t(category.titleKey)}
                </button>
              );
            })}

            {markerBox && (
              <motion.span
                className="pointer-events-none absolute left-0 w-[2px] overflow-hidden rounded-full"
                initial={{ top: markerBox.top + 2, height: markerBox.height - 4, opacity: 0 }}
                animate={{
                  top: markerBox.top + 2,
                  height: markerBox.height - 4,
                  opacity: 1,
                }}
                transition={{ type: "spring", stiffness: 550, damping: 42 }}
              >
                {/* 彩色带：弹簧比滑条慢，滑动瞬间色彩从条身流过；停稳后只剩目标栏目那一格 */}
                <motion.span
                  className="absolute inset-x-0 top-0"
                  style={{
                    height: `${CATEGORY_COLORS.length * 100}%`,
                    background: CATEGORY_STRIP_GRADIENT,
                  }}
                  animate={{ y: `-${(activeIndex * 100) / CATEGORY_COLORS.length}%` }}
                  transition={{ type: "spring", stiffness: 180, damping: 26 }}
                />
              </motion.span>
            )}
          </nav>

          {/* 右栏：当前栏目下的选项（上下滑动过渡） */}
          <div className="min-w-0 flex-1">
            <AnimatePresence mode="wait" initial={false} custom={direction}>
              <motion.div
                key={active}
                variants={panelVariants}
                custom={direction}
                initial="enter"
                animate="center"
                exit="exit"
                transition={{ duration: 0.28, ease: [0.32, 0.72, 0, 1] }}
              >
                <div className="mb-6 text-xs text-muted-foreground">
                  {t(CATEGORIES.find((c) => c.key === active)!.titleKey)}
                </div>
                <div className="flex flex-col gap-8">
                  {entries.map((entry) => {
                    const Icon = entry.icon;
                    return (
                      <Link
                        key={entry.to}
                        to={entry.to}
                        className="group flex items-center gap-6"
                        onClick={openEntry(entry)}
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex items-baseline gap-3">
                            <span className="text-2xl text-foreground group-hover:underline">
                              {t(entry.titleKey)}
                            </span>
                            {entry.statusBadge && (
                              <span
                                className={
                                  terminalMode
                                    ? "text-xs text-primary"
                                    : "text-xs text-muted-foreground"
                                }
                              >
                                {terminalMode
                                  ? t("settings_page.mode_terminal")
                                  : t("settings_page.mode_only")}
                              </span>
                            )}
                          </div>
                          <div className="mt-1 truncate text-xs text-muted-foreground">
                            {t(entry.descKey)}
                          </div>
                        </div>
                        <div
                          data-zoom-icon
                          className="flex size-10 shrink-0 items-center justify-center rounded-[2px] bg-foreground/10 text-foreground"
                        >
                          <Icon className="size-4" />
                        </div>
                      </Link>
                    );
                  })}
                </div>
              </motion.div>
            </AnimatePresence>
          </div>
        </div>

        {/* 移动端：单列手风琴——大类作折叠头（默认展开、可逐组收起），
          功能项收在大类底下横排展示，不做二级菜单 */}
        <div className="mt-6 flex flex-col desk:hidden">
          {CATEGORIES.map((category, index) => {
            const collapsed = collapsedKeys.includes(category.key);
            return (
              <div key={category.key} className="pb-4">
                <button
                  type="button"
                  aria-expanded={!collapsed}
                  className="flex min-h-12 w-full items-center gap-2.5 py-3 text-left"
                  onClick={() => {
                    const next = collapsedKeys.includes(category.key)
                      ? collapsedKeys.filter((key) => key !== category.key)
                      : [...collapsedKeys, category.key];
                    setCollapsedKeys(next);
                    writeCollapsedKeys(next);
                  }}
                >
                  <span
                    className="h-4 w-[3px] shrink-0 rounded-full"
                    style={{ background: CATEGORY_COLORS[index] }}
                  />
                  <span className="flex-1 text-sm font-medium text-foreground">
                    {t(category.titleKey)}
                  </span>
                  <ChevronDown
                    className={cn(
                      "size-4 shrink-0 text-muted-foreground transition-transform",
                      collapsed && "-rotate-90",
                    )}
                  />
                </button>
                {!collapsed && (
                  <div className="flex flex-col pb-2">
                    {visibleEntries(category.key).map((entry) => {
                      const Icon = entry.icon;
                      return (
                        <Link
                          key={entry.to}
                          to={entry.to}
                          className="group flex min-h-14 items-center gap-3 rounded-lg px-2 transition hover:bg-accent/60"
                          onClick={openEntry(entry)}
                        >
                          <div
                            data-zoom-icon
                            className="flex size-9 shrink-0 items-center justify-center rounded-[2px] bg-foreground/10 text-foreground"
                          >
                            <Icon className="size-4" />
                          </div>
                          <div className="min-w-0 flex-1">
                            <div className="flex items-baseline gap-2">
                              <span className="truncate text-sm text-foreground">
                                {t(entry.titleKey)}
                              </span>
                              {entry.statusBadge && (
                                <span
                                  className={
                                    terminalMode
                                      ? "text-xs text-primary"
                                      : "text-xs text-muted-foreground"
                                  }
                                >
                                  {terminalMode
                                    ? t("settings_page.mode_terminal")
                                    : t("settings_page.mode_only")}
                                </span>
                              )}
                            </div>
                            <div className="truncate text-xs text-muted-foreground">
                              {t(entry.descKey)}
                            </div>
                          </div>
                        </Link>
                      );
                    })}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </motion.div>
    </div>
  );
}
