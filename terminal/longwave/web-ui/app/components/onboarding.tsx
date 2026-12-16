import * as React from "react";

import { ArrowLeft, ArrowRight, Check, CircleCheck, HardDrive, Radio } from "lucide-react";
import { AnimatePresence, motion, type Variants } from "motion/react";
import { useTranslation } from "react-i18next";

import Logo from "~/components/logo";
import { useTheme, type ThemeMode } from "~/components/theme-provider";
import { Button } from "~/components/ui/button";
import { Input } from "~/components/ui/input";
import { patchSettings } from "~/lib/settings-patch";
import api from "~/services/api";
import { useSettingsStore } from "~/stores";

/** 首次启动引导（移动端 #7 / 桌面端 #2）。完成标记按设备存 localStorage，不随设置同步。 */
const ONBOARDING_STORAGE_KEY = "lw-onboarding-v1";

const COLOR_MODES: ThemeMode[] = ["system", "light", "dark"];

type ThemeChoice = "black" | "minimal";

const THEME_OPTIONS: Array<{ value: ThemeChoice; labelKey: string; descKey: string }> = [
  { value: "black", labelKey: "theme_black", descKey: "theme_black_desc" },
  { value: "minimal", labelKey: "theme_minimal", descKey: "theme_minimal_desc" },
];

const THEME_PREVIEWS: Record<
  ThemeChoice,
  { background: string; sidebar: string; accent: string; line: string; dim: string }
> = {
  black: {
    background: "#0A0A0A",
    sidebar: "#070707",
    accent: "#FFFFFF",
    line: "#FAFAFA",
    dim: "#5C5C5C",
  },
  minimal: {
    background: "#0F1012",
    sidebar: "#151619",
    accent: "#8CB0FF",
    line: "#E6E7EA",
    dim: "#5C6068",
  },
};

/** 工作模式：终端（连电台，stationConfig.enabled=true）/ ONLY（纯本地，不连电台）。 */
type WorkMode = "terminal" | "only";

const WORK_MODE_OPTIONS: Array<{
  value: WorkMode;
  icon: React.ComponentType<{ className?: string }>;
  labelKey: string;
  descKey: string;
}> = [
  {
    value: "terminal",
    icon: Radio,
    labelKey: "mode_terminal",
    descKey: "mode_terminal_desc",
  },
  {
    value: "only",
    icon: HardDrive,
    labelKey: "mode_only",
    descKey: "mode_only_desc",
  },
];

/** 步骤转场：前进从左滑入、后退从右滑入，配合淡入与轻微缩放 */
const STEP_VARIANTS: Variants = {
  enter: (direction: number) => ({
    opacity: 0,
    x: direction > 0 ? 36 : -36,
    scale: 0.985,
  }),
  center: {
    opacity: 1,
    x: 0,
    scale: 1,
    transition: { type: "spring", stiffness: 430, damping: 36, mass: 0.8 },
  },
  exit: (direction: number) => ({
    opacity: 0,
    x: direction > 0 ? -28 : 28,
    scale: 0.985,
    transition: { duration: 0.14, ease: "easeIn" },
  }),
};

function isOnboardingDone(): boolean {
  if (typeof window === "undefined") return true;
  try {
    return window.localStorage.getItem(ONBOARDING_STORAGE_KEY) === "1";
  } catch {
    return true;
  }
}

export function OnboardingGate() {
  const [done, setDone] = React.useState<boolean>(() => isOnboardingDone());

  if (done) return null;

  return (
    <OnboardingWizard
      onFinish={() => {
        try {
          window.localStorage.setItem(ONBOARDING_STORAGE_KEY, "1");
        } catch {
          // 存储不可用时仅影响下次是否再显示
        }
        setDone(true);
      }}
    />
  );
}

function OnboardingWizard({ onFinish }: { onFinish: () => void }) {
  const { t, i18n } = useTranslation();
  const { theme, setTheme, setColorTheme } = useTheme();
  const settings = useSettingsStore((state) => state.settings);

  const [step, setStep] = React.useState(0);
  const [direction, setDirection] = React.useState<1 | -1>(1);

  const goTo = React.useCallback(
    (next: number) => {
      setDirection(next >= step ? 1 : -1);
      setStep(next);
    },
    [step],
  );

  // 工作模式默认终端（用户拍板）；选 ONLY 时在「下一步」落盘 enabled=false
  const [modeChoice, setModeChoice] = React.useState<WorkMode>("terminal");
  const [themeChoice, setThemeChoice] = React.useState<ThemeChoice | null>(null);
  const [baseUrl, setBaseUrl] = React.useState("");
  const [token, setToken] = React.useState("");
  const [testing, setTesting] = React.useState(false);
  const [testResult, setTestResult] = React.useState<{ ok: boolean; text: string } | null>(null);
  const [saving, setSaving] = React.useState(false);
  const [saveError, setSaveError] = React.useState<string | null>(null);
  const [accountSaved, setAccountSaved] = React.useState(false);
  const prefilledRef = React.useRef(false);

  React.useEffect(() => {
    if (prefilledRef.current || !settings) return;
    prefilledRef.current = true;
    const raw = (settings as unknown as Record<string, unknown>).stationConfig as
      | { baseUrl?: string; token?: string }
      | undefined;
    if (typeof raw?.baseUrl === "string" && raw.baseUrl) setBaseUrl(raw.baseUrl);
    if (typeof raw?.token === "string" && raw.token) setToken(raw.token);
  }, [settings]);

  const isZh = i18n.language.toLowerCase().startsWith("zh");
  const selectedTheme: ThemeChoice =
    themeChoice ?? (settings?.themeId === "minimal" ? "minimal" : "black");

  const selectTheme = (value: ThemeChoice) => {
    setThemeChoice(value);
    setColorTheme("default");
    void patchSettings({ themeId: value }).catch(() => null);
  };

  const selectMode = (mode: ThemeMode) => {
    setTheme(mode);
    void patchSettings({ desktopThemeMode: mode.toUpperCase() }).catch(() => null);
  };

  const testConnection = async () => {
    const url = baseUrl.trim();
    const tk = token.trim();
    if (!url || !tk) return;
    setTesting(true);
    setTestResult(null);
    try {
      const res = await api.post<{ ok: boolean; providers: number }>("station/test", {
        baseUrl: url,
        token: tk,
      });
      setTestResult({
        ok: true,
        text: t("settings_page.account_test_ok", { count: res.providers }),
      });
    } catch (error) {
      setTestResult({ ok: false, text: error instanceof Error ? error.message : String(error) });
    } finally {
      setTesting(false);
    }
  };

  const saveAccount = async () => {
    const url = baseUrl.trim().replace(/\/+$/, "");
    const tk = token.trim();
    if (!url || !tk) return;
    setSaving(true);
    setSaveError(null);
    try {
      await patchSettings({
        stationConfig: { enabled: true, baseUrl: url, token: tk },
        // 首次登录电台即启用 Longwave Sync（后端检测到 stationConfig 变化也会立刻同步一轮）
        webDavConfig: { ...settings?.webDavConfig, liveSyncEnabled: true },
      });
      setAccountSaved(true);
      goTo(4);
    } catch (error) {
      setSaveError(error instanceof Error ? error.message : String(error));
    } finally {
      setSaving(false);
    }
  };

  const skipAccount = () => {
    setAccountSaved(false);
    goTo(4);
  };

  // 模式页「下一步」：选 ONLY 就显式关掉终端模式。stationConfig 在后端是顶层浅合并，
  // 必须带上已预填的地址/令牌一起写，避免把凭据冲掉。
  const commitModeAndNext = () => {
    if (modeChoice === "only") {
      void patchSettings({
        stationConfig: { enabled: false, baseUrl, token },
      }).catch(() => null);
    }
    goTo(2);
  };

  const colorLabel =
    selectedTheme === "minimal" ? t("onboarding.theme_minimal") : t("onboarding.theme_black");

  const totalSteps = 4;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="onboarding-title"
      className="fixed inset-0 z-[100] flex flex-col bg-background text-foreground"
    >
      <header className="flex h-14 shrink-0 items-center justify-between gap-2 px-4 desk:px-8">
        <div className="flex items-center gap-1">
          {step > 0 && step < 4 ? (
            <Button
              variant="ghost"
              size="icon-sm"
              className="rounded-[3px]"
              onClick={() => goTo(step - 1)}
              aria-label={t("onboarding.back")}
            >
              <ArrowLeft className="size-4" />
            </Button>
          ) : null}
        </div>
        <div className="flex items-center gap-1">
          <Button
            variant="ghost"
            size="sm"
            className="rounded-[3px] text-muted-foreground"
            onClick={() => void i18n.changeLanguage(isZh ? "en-US" : "zh-CN")}
          >
            {isZh ? "EN" : "中文"}
          </Button>
          {step < 4 ? (
            <Button
              variant="ghost"
              size="sm"
              className="rounded-[3px] text-muted-foreground"
              onClick={onFinish}
            >
              {t("onboarding.skip")}
            </Button>
          ) : null}
        </div>
      </header>

      <main className="flex flex-1 justify-center overflow-y-auto px-5 pb-8 desk:px-8">
        <div className="my-auto w-full max-w-md space-y-6 desk:max-w-lg">
          {step >= 1 ? (
            <div className="flex gap-1.5" aria-hidden="true">
              {Array.from({ length: totalSteps }, (_, index) => {
                const reached = index + 1 <= step;
                return (
                  <motion.span
                    key={index}
                    initial={false}
                    animate={{ scaleX: reached ? 1 : 0.72, opacity: reached ? 1 : 0.6 }}
                    transition={{ type: "spring", stiffness: 520, damping: 38 }}
                    style={{ transformOrigin: "left center" }}
                    className={
                      "h-1 flex-1 rounded-full transition-colors duration-300 " +
                      (reached ? "bg-foreground" : "bg-muted")
                    }
                  />
                );
              })}
            </div>
          ) : null}

          <AnimatePresence mode="wait" initial={false} custom={direction}>
            <motion.div
              key={step}
              custom={direction}
              variants={STEP_VARIANTS}
              initial="enter"
              animate="center"
              exit="exit"
              className="w-full"
            >
              {step === 0 ? (
                <div className="flex flex-col items-center gap-6 py-8 text-center">
                  <motion.div
                    initial={{ opacity: 0, y: 12 }}
                    animate={{ opacity: 1, y: 0 }}
                    transition={{ duration: 0.35, ease: "easeOut" }}
                    className="flex flex-col items-center gap-4"
                  >
                    <Logo className="size-14 text-black dark:text-white" />
                    <span className="longwave-wordmark">LONGWAVE</span>
                  </motion.div>
                  <div className="space-y-2">
                    <h1 id="onboarding-title" className="text-2xl font-semibold">
                      {t("onboarding.welcome_title")}
                    </h1>
                    <p className="text-sm leading-relaxed text-muted-foreground">
                      {t("onboarding.welcome_desc")}
                    </p>
                  </div>
                  <ul className="w-full space-y-2.5 text-left text-sm text-muted-foreground">
                    {[
                      t("onboarding.welcome_point_mode"),
                      t("onboarding.welcome_point_color"),
                      t("onboarding.welcome_point_account"),
                    ].map((item) => (
                      <li key={item} className="flex items-center gap-2.5">
                        <Check className="size-4 shrink-0 text-foreground" />
                        <span>{item}</span>
                      </li>
                    ))}
                  </ul>
                  <Button size="lg" className="w-full rounded-[3px]" onClick={() => goTo(1)}>
                    {t("onboarding.start")}
                    <ArrowRight className="size-4" />
                  </Button>
                </div>
              ) : null}

              {step === 1 ? (
                <div className="space-y-5">
                  <div className="space-y-1.5">
                    <h1 id="onboarding-title" className="text-xl font-semibold">
                      {t("onboarding.mode_title")}
                    </h1>
                    <p className="text-sm text-muted-foreground">{t("onboarding.mode_desc")}</p>
                  </div>
                  <div className="space-y-3">
                    {WORK_MODE_OPTIONS.map((option) => {
                      const selected = modeChoice === option.value;
                      const Icon = option.icon;
                      return (
                        <button
                          key={option.value}
                          type="button"
                          aria-pressed={selected}
                          onClick={() => setModeChoice(option.value)}
                          className={
                            "flex w-full items-start gap-3 rounded-card border p-4 text-left transition-colors " +
                            (selected
                              ? "border-primary ring-2 ring-ring/40"
                              : "border-border hover:bg-accent/50")
                          }
                        >
                          <Icon className="mt-0.5 size-5 shrink-0" />
                          <span className="min-w-0 flex-1">
                            <span className="flex items-center justify-between gap-2">
                              <span className="text-sm font-medium">
                                {t(`onboarding.${option.labelKey}`)}
                              </span>
                              <Check
                                className={
                                  selected
                                    ? "size-4 shrink-0 text-primary"
                                    : "size-4 shrink-0 opacity-0"
                                }
                              />
                            </span>
                            <span className="mt-0.5 block text-xs leading-relaxed text-muted-foreground">
                              {t(`onboarding.${option.descKey}`)}
                            </span>
                          </span>
                        </button>
                      );
                    })}
                  </div>
                  <Button size="lg" className="w-full rounded-[3px]" onClick={commitModeAndNext}>
                    {t("onboarding.next")}
                    <ArrowRight className="size-4" />
                  </Button>
                </div>
              ) : null}

              {step === 2 ? (
                <div className="space-y-5">
                  <div className="space-y-1.5">
                    <h1 id="onboarding-title" className="text-xl font-semibold">
                      {t("onboarding.color_title")}
                    </h1>
                    <p className="text-sm text-muted-foreground">{t("onboarding.color_desc")}</p>
                  </div>
                  <div className="grid grid-cols-2 gap-3">
                    {THEME_OPTIONS.map((option) => {
                      const selected = selectedTheme === option.value;
                      return (
                        <button
                          key={option.value}
                          type="button"
                          aria-pressed={selected}
                          onClick={() => selectTheme(option.value)}
                          className={
                            "rounded-card border p-2.5 text-left transition-colors " +
                            (selected
                              ? "border-primary ring-2 ring-ring/40"
                              : "border-border hover:bg-accent/50")
                          }
                        >
                          <ThemePreview preview={THEME_PREVIEWS[option.value]} />
                          <div className="mt-2.5 flex items-center justify-between gap-2">
                            <span className="text-sm font-medium">
                              {t(`onboarding.${option.labelKey}`)}
                            </span>
                            <Check
                              className={
                                selected
                                  ? "size-4 shrink-0 text-primary"
                                  : "size-4 shrink-0 opacity-0"
                              }
                            />
                          </div>
                          <div className="mt-0.5 text-xs leading-relaxed text-muted-foreground">
                            {t(`onboarding.${option.descKey}`)}
                          </div>
                        </button>
                      );
                    })}
                  </div>
                  <div className="flex items-center justify-between gap-3 px-1">
                    <span className="text-sm">{t("onboarding.color_mode_label")}</span>
                    <div className="flex gap-1">
                      {COLOR_MODES.map((mode) => (
                        <button
                          key={mode}
                          type="button"
                          className={
                            "rounded-[3px] px-3 py-1.5 text-xs transition-colors " +
                            (theme === mode
                              ? "bg-accent text-foreground"
                              : "text-muted-foreground hover:bg-accent/50")
                          }
                          onClick={() => selectMode(mode)}
                        >
                          {t(`settings_page.color_mode_${mode}`)}
                        </button>
                      ))}
                    </div>
                  </div>
                  <Button
                    size="lg"
                    className="w-full rounded-[3px]"
                    onClick={() => goTo(modeChoice === "terminal" ? 3 : 4)}
                  >
                    {t("onboarding.next")}
                    <ArrowRight className="size-4" />
                  </Button>
                </div>
              ) : null}

              {step === 3 ? (
                <div className="space-y-5">
                  <div className="space-y-1.5">
                    <h1 id="onboarding-title" className="text-xl font-semibold">
                      {t("onboarding.account_title")}
                    </h1>
                    <p className="text-sm text-muted-foreground">{t("onboarding.account_desc")}</p>
                  </div>
                  <div className="space-y-3">
                    <label className="block">
                      <span className="mb-1 block text-sm">
                        {t("settings_page.account_base_url")}
                      </span>
                      <Input
                        value={baseUrl}
                        onChange={(event) => {
                          setBaseUrl(event.target.value);
                          setTestResult(null);
                          setSaveError(null);
                        }}
                        placeholder={t("onboarding.account_url_placeholder")}
                        inputMode="url"
                        autoCapitalize="off"
                        autoCorrect="off"
                        spellCheck={false}
                        disabled={saving}
                      />
                    </label>
                    <label className="block">
                      <span className="mb-1 block text-sm">{t("settings_page.account_token")}</span>
                      <Input
                        type="password"
                        value={token}
                        onChange={(event) => {
                          setToken(event.target.value);
                          setTestResult(null);
                          setSaveError(null);
                        }}
                        placeholder={t("onboarding.account_token_placeholder")}
                        autoCapitalize="off"
                        autoCorrect="off"
                        spellCheck={false}
                        disabled={saving}
                      />
                    </label>
                    <p className="text-xs leading-relaxed text-muted-foreground">
                      {t("onboarding.account_hint")}
                    </p>
                  </div>
                  <div className="space-y-2">
                    <div className="flex flex-wrap items-center gap-2.5">
                      <Button
                        variant="outline"
                        size="sm"
                        className="rounded-[3px]"
                        onClick={() => void testConnection()}
                        disabled={testing || saving || !baseUrl.trim() || !token.trim()}
                      >
                        {testing
                          ? t("settings_page.account_testing")
                          : t("settings_page.account_test")}
                      </Button>
                      {testResult ? (
                        <span
                          className={
                            "text-xs leading-relaxed break-words " +
                            (testResult.ok
                              ? "text-emerald-600 dark:text-emerald-400"
                              : "text-destructive")
                          }
                        >
                          {testResult.text}
                        </span>
                      ) : null}
                    </div>
                    {saveError ? (
                      <div className="rounded-md bg-destructive/10 px-3 py-2 text-xs break-words text-destructive">
                        {saveError}
                      </div>
                    ) : null}
                  </div>
                  <div className="flex items-center justify-between gap-2 pt-1">
                    <Button
                      variant="ghost"
                      className="rounded-[3px]"
                      onClick={skipAccount}
                      disabled={saving}
                    >
                      {t("onboarding.account_skip")}
                    </Button>
                    <Button
                      className="rounded-[3px]"
                      onClick={() => void saveAccount()}
                      disabled={saving || testing || !baseUrl.trim() || !token.trim()}
                    >
                      {saving ? t("onboarding.saving") : t("onboarding.account_save_continue")}
                    </Button>
                  </div>
                </div>
              ) : null}

              {step === 4 ? (
                <div className="flex flex-col items-center gap-5 py-6 text-center">
                  <div className="flex size-14 items-center justify-center rounded-full bg-muted">
                    <CircleCheck className="size-7" />
                  </div>
                  <div className="space-y-1.5">
                    <h1 id="onboarding-title" className="text-xl font-semibold">
                      {t("onboarding.done_title")}
                    </h1>
                    <p className="text-sm text-muted-foreground">{t("onboarding.done_desc")}</p>
                  </div>
                  <div className="w-full space-y-2.5 rounded-xl bg-muted/50 p-4 text-left text-sm">
                    <SummaryRow label={t("onboarding.summary_color")} value={colorLabel} />
                    <SummaryRow
                      label={t("onboarding.summary_mode")}
                      value={t(`settings_page.color_mode_${theme}`)}
                    />
                    <SummaryRow
                      label={t("onboarding.summary_workmode")}
                      value={
                        modeChoice === "terminal"
                          ? t("onboarding.summary_workmode_terminal")
                          : t("onboarding.summary_workmode_only")
                      }
                    />
                    {modeChoice === "terminal" ? (
                      <SummaryRow
                        label={t("onboarding.summary_account")}
                        value={
                          accountSaved
                            ? t("onboarding.summary_account_connected")
                            : t("onboarding.summary_account_skipped")
                        }
                      />
                    ) : null}
                  </div>
                  {accountSaved ? (
                    <p className="text-xs text-muted-foreground">
                      {t("settings_page.account_saved_restart")}
                    </p>
                  ) : null}
                  <Button size="lg" className="w-full rounded-[3px]" onClick={onFinish}>
                    {t("onboarding.finish")}
                  </Button>
                </div>
              ) : null}
            </motion.div>
          </AnimatePresence>
        </div>
      </main>
    </div>
  );
}

function ThemePreview({ preview }: { preview: (typeof THEME_PREVIEWS)[ThemeChoice] }) {
  return (
    <div
      className="overflow-hidden rounded-card p-2"
      style={{ background: preview.background }}
      aria-hidden="true"
    >
      <div className="flex h-16 gap-2">
        <div className="w-1/3 rounded-sm" style={{ background: preview.sidebar }} />
        <div className="flex flex-1 flex-col justify-center gap-1.5">
          <div className="h-2 w-1/2 rounded-full" style={{ background: preview.accent }} />
          <div className="h-1.5 w-3/4 rounded-full" style={{ background: preview.line }} />
          <div className="h-1.5 w-1/2 rounded-full" style={{ background: preview.dim }} />
        </div>
      </div>
    </div>
  );
}

function SummaryRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <span className="text-muted-foreground">{label}</span>
      <span className="font-medium">{value}</span>
    </div>
  );
}
