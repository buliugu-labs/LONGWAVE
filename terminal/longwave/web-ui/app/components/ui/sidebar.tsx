"use client"

import * as React from "react"
import { cva, type VariantProps } from "class-variance-authority"
import { PanelLeftIcon } from "lucide-react"
import { Slot } from "radix-ui"

import { registerNativeBackHandler } from "~/lib/native-back"
import { cn } from "~/lib/utils"
import { Button } from "~/components/ui/button"
import { Input } from "~/components/ui/input"
import { Separator } from "~/components/ui/separator"
import { Skeleton } from "~/components/ui/skeleton"
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "~/components/ui/tooltip"

const SIDEBAR_COOKIE_NAME = "sidebar_state"
const SIDEBAR_COOKIE_MAX_AGE = 60 * 60 * 24 * 7
const SIDEBAR_WIDTH = "21rem"
const SIDEBAR_WIDTH_MOBILE = "18rem"
const SIDEBAR_WIDTH_ICON = "3rem"
const SIDEBAR_KEYBOARD_SHORTCUT = "b"

// #33 重做（大肥鱼 12-20 判据）：侧栏「合拢」判据 = 窄宽 或 竖屏。
// 窄宽(<1024) 或 竖屏(高>宽) → 合拢进抽屉（默认收起）；
// 宽且横屏（桌面 / 横屏平板）→ 保持 inline 21rem 默认展开共存（B1 平板推挤语义）。
// 同步初始态 + resize/orientationchange 响应。替代 useIsMobile(768)——旧判据平板竖屏
// (≥768) 返回 false 致 inline 恒展开、且 SSR 期恒 true 使 defaultOpen 不跟随，#33 no-op 根因。
function useNarrowOrPortrait() {
  const compute = () =>
    typeof window !== "undefined" &&
    (window.innerWidth < 1024 || window.innerHeight > window.innerWidth)
  const [narrow, setNarrow] = React.useState(compute)
  React.useEffect(() => {
    const onResize = () => setNarrow(compute())
    onResize()
    window.addEventListener("resize", onResize)
    window.addEventListener("orientationchange", onResize)
    return () => {
      window.removeEventListener("resize", onResize)
      window.removeEventListener("orientationchange", onResize)
    }
  }, [])
  return narrow
}

type SidebarContextProps = {
  state: "expanded" | "collapsed"
  open: boolean
  setOpen: (open: boolean) => void
  openMobile: boolean
  setOpenMobile: (open: boolean) => void
  isMobile: boolean
  toggleSidebar: () => void
}

const SidebarContext = React.createContext<SidebarContextProps | null>(null)

function useSidebar() {
  const context = React.useContext(SidebarContext)
  if (!context) {
    throw new Error("useSidebar must be used within a SidebarProvider.")
  }

  return context
}

function SidebarProvider({
  defaultOpen = true,
  open: openProp,
  onOpenChange: setOpenProp,
  className,
  style,
  children,
  ...props
}: React.ComponentProps<"div"> & {
  defaultOpen?: boolean
  open?: boolean
  onOpenChange?: (open: boolean) => void
}) {
  // #33：此处 isMobile 语义 = 「应合拢」（窄宽或竖屏），判据见 useNarrowOrPortrait
  const isMobile = useNarrowOrPortrait()
  const [openMobile, setOpenMobile] = React.useState(false)

  // This is the internal state of the sidebar.
  // We use openProp and setOpenProp for control from outside the component.
  const [_open, _setOpen] = React.useState(defaultOpen)
  const open = openProp ?? _open
  const setOpen = React.useCallback(
    (value: boolean | ((value: boolean) => boolean)) => {
      const openState = typeof value === "function" ? value(open) : value
      if (setOpenProp) {
        setOpenProp(openState)
      } else {
        _setOpen(openState)
      }

      // This sets the cookie to keep the sidebar state.
      document.cookie = `${SIDEBAR_COOKIE_NAME}=${openState}; path=/; max-age=${SIDEBAR_COOKIE_MAX_AGE}`
    },
    [setOpenProp, open]
  )

  // Helper to toggle the sidebar.
  const toggleSidebar = React.useCallback(() => {
    return isMobile ? setOpenMobile((open) => !open) : setOpen((open) => !open)
  }, [isMobile, setOpen, setOpenMobile])

  // Adds a keyboard shortcut to toggle the sidebar.
  React.useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (
        event.key === SIDEBAR_KEYBOARD_SHORTCUT &&
        (event.metaKey || event.ctrlKey)
      ) {
        event.preventDefault()
        toggleSidebar()
      }
    }

    window.addEventListener("keydown", handleKeyDown)
    return () => window.removeEventListener("keydown", handleKeyDown)
  }, [toggleSidebar])

  // 系统返回桥：移动端抽屉开着时，返回先关抽屉，不落 history 后退/退出应用
  React.useEffect(() => {
    if (!isMobile || !openMobile) return
    return registerNativeBackHandler(() => {
      setOpenMobile(false)
      return true
    })
  }, [isMobile, openMobile])

  // We add a state so that we can do data-state="expanded" or "collapsed".
  // This makes it easier to style the sidebar with Tailwind classes.
  const state = open ? "expanded" : "collapsed"

  const contextValue = React.useMemo<SidebarContextProps>(
    () => ({
      state,
      open,
      setOpen,
      isMobile,
      openMobile,
      setOpenMobile,
      toggleSidebar,
    }),
    [state, open, setOpen, isMobile, openMobile, setOpenMobile, toggleSidebar]
  )

  return (
    <SidebarContext.Provider value={contextValue}>
      <TooltipProvider delayDuration={0}>
        <div
          data-slot="sidebar-wrapper"
          style={
            {
              "--sidebar-width": SIDEBAR_WIDTH,
              "--sidebar-width-icon": SIDEBAR_WIDTH_ICON,
              ...style,
            } as React.CSSProperties
          }
          className={cn(
            "group/sidebar-wrapper has-data-[variant=inset]:bg-sidebar flex min-h-svh w-full",
            className
          )}
          {...props}
        >
          {children}
        </div>
      </TooltipProvider>
    </SidebarContext.Provider>
  )
}

// 抽屉 / 平板推挤侧栏共用的手感参数：两端阈值、甩速判据保持一致。
const DRAWER_LOCK_DX = 10
const DRAWER_COMMIT_PROGRESS = 0.4
const DRAWER_FLICK_VELOCITY = 0.5 // px/ms，同向甩速超过即提交

// 移动端抽屉的触摸起点判定（配合 useMobileDrawerDrag 的常挂载抽屉）：
// 关闭态只认左侧区（视口 75% 内）起滑——这是"拉出"手势的合法起点
// （窄边缘带太难触发，Telegram 类应用同策略）；展开态全屏任意位置可收起。
// Android 全面屏手势的"返回"区占最外缘 ~20dp，从那里起滑会被系统吃掉，属预期。
function mobileDrawerCanStart(open: boolean, clientX: number) {
  if (open) return true
  return clientX <= window.innerWidth * 0.75
}

// 移动端：常挂载覆盖抽屉的双向跟手拖拽（拉出 / 收起）。
// 旧实现是阈值式拉出（滑过 56px 才挂载 Radix Sheet 播入场关键帧），手指与动画
// 断开 → 用户反馈"拉出会卡一下"。现改为与平板推挤式同架构：
// - 面板 + 遮罩常驻 DOM（关闭态 transform 屏外），手势直接拖着走；
// - 关闭态：左侧区右滑 → 抽屉贴手指滑入，遮罩同步淡入（translateX -width→0）；
// - 展开态：全屏任意位置左滑 → 抽屉贴手指滑出，遮罩同步淡出（translateX 0→-width）；
// - 松手：行程 >40% 或同向甩速 >0.5px/ms → 提交，否则弹回原位；
// - 松手统一「清内联样式 +（提交时）setOpenMobile」：计算值回到 class 驱动值，
//   面板自带的 transition-transform duration-200 从手指位置自动补间到目标——
//   提交/弹回/两个方向共用同一条收尾路径，无需手写 settle 动画；
// - 横向主导（|dx|>10 且 |dx|>1.2|dy|）才接管并锁轴，抽屉内纵向滚列表不受扰；
// - 弹层（菜单/对话框/popper）与分隔拖拽柄内的触摸不算手势起点。
function useMobileDrawerDrag(
  panel: HTMLDivElement | null,
  overlay: HTMLDivElement | null
) {
  const { isMobile, openMobile, setOpenMobile } = useSidebar()

  React.useEffect(() => {
    if (!isMobile || !panel) return

    let startX = 0
    let startY = 0
    let startAt = 0
    let rawDx = 0
    let tracking = false
    let dragging = false
    let clamped = 0

    const clearInline = () => {
      panel.style.transition = ""
      panel.style.translate = ""
      if (overlay) {
        overlay.style.transition = ""
        overlay.style.opacity = ""
      }
    }

    const onTouchStart = (e: TouchEvent) => {
      const t = e.touches[0]
      if (t === undefined) return
      const el = e.target
      if (
        el instanceof Element &&
        el.closest(
          '[role="menu"],[role="dialog"],[role="separator"],[data-slot="resizable-handle"],[data-radix-popper-content-wrapper]',
        )
      ) {
        return
      }
      if (!mobileDrawerCanStart(openMobile, t.clientX)) return
      startX = t.clientX
      startY = t.clientY
      startAt = performance.now()
      rawDx = 0
      tracking = true
      dragging = false
      clamped = 0
    }
    const onTouchMove = (e: TouchEvent) => {
      if (!tracking) return
      const t = e.touches[0]
      if (t === undefined) return
      const dx = t.clientX - startX
      const dy = t.clientY - startY
      rawDx = dx
      if (!dragging) {
        // 横向主导才接管（纵向留给列表滚动）；接管后锁轴跟手
        if (
          Math.abs(dx) <= DRAWER_LOCK_DX ||
          Math.abs(dx) <= Math.abs(dy) * 1.2
        ) {
          return
        }
        // 方向要与当前状态匹配：展开态只认左滑（收起），关闭态只认右滑（拉出）
        if (openMobile ? dx > 0 : dx < 0) {
          tracking = false
          return
        }
        dragging = true
        panel.style.transition = "none"
        if (overlay) overlay.style.transition = "none"
      }
      e.preventDefault()
      const width = panel.offsetWidth || 1
      if (openMobile) {
        // 收起：0 → -width，遮罩 1 → 0
        clamped = Math.min(0, Math.max(-width, dx))
        panel.style.translate = `${clamped}px`
        if (overlay) overlay.style.opacity = String(1 + clamped / width)
      } else {
        // 拉出：-width → 0，遮罩 0 → 1
        // 注意：Tailwind v4 的 -translate-x-full / translate-x-0 走 CSS translate 属性
        // （不是 transform），内联必须同属性接管，否则两个位移叠加会双倍偏移
        clamped = Math.min(width, Math.max(0, dx))
        panel.style.translate = `${clamped - width}px`
        if (overlay) overlay.style.opacity = String(clamped / width)
      }
    }
    const finish = (cancelled: boolean) => {
      if (!tracking) return
      tracking = false
      if (!dragging) return
      dragging = false
      const width = panel.offsetWidth || 1
      const progress = (openMobile ? -clamped : clamped) / width
      const velocity = rawDx / Math.max(1, performance.now() - startAt)
      const commit =
        !cancelled &&
        (progress > DRAWER_COMMIT_PROGRESS ||
          (openMobile
            ? velocity < -DRAWER_FLICK_VELOCITY
            : velocity > DRAWER_FLICK_VELOCITY))
      // 清内联 → class 值 + 已有过渡接手补间；提交则同时翻状态
      clearInline()
      if (commit) setOpenMobile(!openMobile)
    }
    const onTouchEnd = () => finish(false)
    const onTouchCancel = () => finish(true)

    window.addEventListener("touchstart", onTouchStart, { passive: true })
    window.addEventListener("touchmove", onTouchMove, { passive: false })
    window.addEventListener("touchend", onTouchEnd)
    window.addEventListener("touchcancel", onTouchCancel)
    return () => {
      window.removeEventListener("touchstart", onTouchStart)
      window.removeEventListener("touchmove", onTouchMove)
      window.removeEventListener("touchend", onTouchEnd)
      window.removeEventListener("touchcancel", onTouchCancel)
      // 兜底清场：拖拽中途被外部关闭（返回键/点遮罩）时不留残姿
      clearInline()
    }
  }, [isMobile, openMobile, setOpenMobile, panel, overlay])
}

// 宽屏推挤式（平板）跟手拖拽：侧栏贴着手指走，可悬停在任意位置，
// 松手按行程/甩速定夺（与手机抽屉同手感标准：推过 40% 或同向快甩 → 提交，否则弹回）。
// - 收起态：从左侧区（视口 75% 内）右滑 → 侧栏跟手滑入，占位条同步展宽（内容被推开）；
// - 展开态：全屏幕任意位置左滑 → 侧栏跟手滑出，占位条同步收窄（用户实测：
//   "在侧栏上右滑收起"反人类，改全屏左滑）；
// - 方向与状态不匹配的手势不接管（展开态右滑/收起态左滑 = 无视）。
// 实现要点：
// - 联动两元素：占位条 width + 容器 left；拖拽期间内联 transition:none 逐帧跟手；
// - 松手统一「清内联样式 +（提交时）setOpen」：计算值回到 class 驱动值，
//   组件已有的 transition-[left/width] duration-200 从手指位置自动补间到目标——
//   提交与弹回共用同一条收尾路径，无需手写 settle 动画；
// - 横向主导（|dx|>10 且 |dx|>1.2|dy|）才接管，接管后 preventDefault 锁轴，
//   纵向滚动/普通点击不受扰；
// - 弹层（菜单/对话框/popper）与分隔拖拽柄内的触摸不算手势起点。

function usePushSidebarDrag(panel: HTMLDivElement | null, gap: HTMLDivElement | null) {
  const { isMobile, open, setOpen } = useSidebar()

  React.useEffect(() => {
    if (isMobile || !panel || !gap) return

    let startX = 0
    let startY = 0
    let startAt = 0
    let rawDx = 0
    let tracking = false
    let dragging = false
    let clamped = 0

    const clearInline = () => {
      panel.style.transition = ""
      panel.style.left = ""
      gap.style.transition = ""
      gap.style.width = ""
    }

    const onTouchStart = (e: TouchEvent) => {
      const t = e.touches[0]
      if (t === undefined) return
      const el = e.target
      if (
        el instanceof Element &&
        el.closest(
          '[role="menu"],[role="dialog"],[role="separator"],[data-slot="resizable-handle"],[data-radix-popper-content-wrapper]',
        )
      ) {
        return
      }
      // 拉出（收起态）需从左侧区起滑；收起（展开态）全屏幕任意位置
      if (!open && t.clientX > window.innerWidth * 0.75) return
      startX = t.clientX
      startY = t.clientY
      startAt = performance.now()
      rawDx = 0
      tracking = true
      dragging = false
      clamped = 0
    }
    const onTouchMove = (e: TouchEvent) => {
      if (!tracking) return
      const t = e.touches[0]
      if (t === undefined) return
      const dx = t.clientX - startX
      const dy = t.clientY - startY
      rawDx = dx
      if (!dragging) {
        if (Math.abs(dx) <= DRAWER_LOCK_DX || Math.abs(dx) <= Math.abs(dy) * 1.2) return
        // 方向要与当前状态匹配：展开态只认左滑（收起），收起态只认右滑（拉出）
        if (open ? dx > 0 : dx < 0) {
          tracking = false
          return
        }
        dragging = true
        panel.style.transition = "none"
        gap.style.transition = "none"
      }
      e.preventDefault()
      const width = panel.offsetWidth || 1
      if (open) {
        // 收起：left 0→-width，占位条 width→0
        clamped = Math.min(0, Math.max(-width, dx))
        panel.style.left = `${clamped}px`
        gap.style.width = `${Math.max(0, width + clamped)}px`
      } else {
        // 拉出：left -width→0，占位条 width 0→width
        clamped = Math.min(width, Math.max(0, dx))
        panel.style.left = `${clamped - width}px`
        gap.style.width = `${clamped}px`
      }
    }
    const finish = (cancelled: boolean) => {
      if (!tracking) return
      tracking = false
      if (!dragging) return
      dragging = false
      const width = panel.offsetWidth || 1
      const progress = (open ? -clamped : clamped) / width
      const velocity = rawDx / Math.max(1, performance.now() - startAt)
      const commit =
        !cancelled &&
        (progress > DRAWER_COMMIT_PROGRESS ||
          (open ? velocity < -DRAWER_FLICK_VELOCITY : velocity > DRAWER_FLICK_VELOCITY))
      // 清内联 → class 值 + 已有过渡接手补间；提交则同时翻状态
      clearInline()
      if (commit) setOpen(!open)
    }
    const onTouchEnd = () => finish(false)
    const onTouchCancel = () => finish(true)

    window.addEventListener("touchstart", onTouchStart, { passive: true })
    window.addEventListener("touchmove", onTouchMove, { passive: false })
    window.addEventListener("touchend", onTouchEnd)
    window.addEventListener("touchcancel", onTouchCancel)
    return () => {
      window.removeEventListener("touchstart", onTouchStart)
      window.removeEventListener("touchmove", onTouchMove)
      window.removeEventListener("touchend", onTouchEnd)
      window.removeEventListener("touchcancel", onTouchCancel)
      // 兜底清场：拖拽中途组件卸载/状态外变时不留残姿
      clearInline()
    }
  }, [isMobile, open, setOpen, panel, gap])
}

function Sidebar({
  side = "left",
  variant = "sidebar",
  collapsible = "offcanvas",
  className,
  children,
  ...props
}: React.ComponentProps<"div"> & {
  side?: "left" | "right"
  variant?: "sidebar" | "floating" | "inset"
  collapsible?: "offcanvas" | "icon" | "none"
}) {
  const { isMobile, state, openMobile, setOpenMobile } = useSidebar()
  // 手机抽屉跟手拖拽挂的两个元素：面板 + 遮罩（常挂载，callback ref 挂载即拿到）
  const [mobilePanel, setMobilePanel] = React.useState<HTMLDivElement | null>(null)
  const [mobileOverlay, setMobileOverlay] = React.useState<HTMLDivElement | null>(null)
  // 遮罩关闭判据：Radix 模态弹层（菜单/对话框）pointerdown 即打开并把 body 置
  // pointer-events:none，面板若无显式 pe 声明会继承 none 而不可命中，遮罩却带显式
  // pointer-events-auto 类（显式声明压过继承）——于是"点面板内按钮"的合成 click
  // 穿透面板落到遮罩上，误触 setOpenMobile(false)（手机端点底部工具钮抽屉缩回的根因）。
  // 只有手势真正始于遮罩（pointerdown 落在遮罩）才允许 click 关闭。
  // 2026-12-31 根修：面板类名补显式 pointer-events-auto（Buliugu 报「关下拉列表时
  // 抽屉跟着滑回」——模态菜单开着时 body pe:none，面板内二次点击命中穿透到遮罩，
  // 700ms 守卫拦不住真 pointerdown）。Radix 菜单 trigger 是 pointerdown 即 toggle
  // （@radix-ui react-dropdown-menu 源码），面板可命中后二次点击直接关菜单、
  // 事件不再落遮罩；本守卫保留作第二道防线（对话框/合成 click 场景）。
  const overlayPressedAt = React.useRef(0)
  useMobileDrawerDrag(mobilePanel, mobileOverlay)
  // 推挤式（平板）跟手拖拽挂的两个联动元素：侧栏容器 + 占位条
  const [desktopPanel, setDesktopPanel] = React.useState<HTMLDivElement | null>(null)
  const [desktopGap, setDesktopGap] = React.useState<HTMLDivElement | null>(null)
  usePushSidebarDrag(desktopPanel, desktopGap)

  if (collapsible === "none") {
    return (
      <div
        data-slot="sidebar"
        className={cn(
          "bg-sidebar text-sidebar-foreground flex h-full w-(--sidebar-width) flex-col",
          className
        )}
        {...props}
      >
        {children}
      </div>
    )
  }

  if (isMobile) {
    return (
      <>
        {/* 遮罩：点击关闭；关闭态 pointer-events-none 不挡底层内容 */}
        <div
          ref={setMobileOverlay}
          data-slot="sidebar-mobile-overlay"
          aria-hidden="true"
          onPointerDown={() => {
            overlayPressedAt.current = performance.now()
          }}
          onClick={() => {
            // 见 overlayPressedAt 注释：穿透 click 不算数
            if (performance.now() - overlayPressedAt.current < 700) {
              setOpenMobile(false)
            }
          }}
          className={cn(
            "fixed inset-0 z-40 bg-black/50 transition-opacity duration-200 ease-linear",
            openMobile
              ? "pointer-events-auto opacity-100"
              : "pointer-events-none opacity-0"
          )}
        />
        {/* 常挂载抽屉面板：跟手拖拽要求元素始终在 DOM（Radix Sheet 关闭即卸载，已弃用）；
            开合只切 transform，过渡由类上的 transition-transform 接管 */}
        <div
          ref={setMobilePanel}
          data-sidebar="sidebar"
          data-slot="sidebar"
          data-mobile="true"
          data-open={openMobile ? "true" : "false"}
          aria-hidden={!openMobile}
          style={
            {
              "--sidebar-width": SIDEBAR_WIDTH_MOBILE,
            } as React.CSSProperties
          }
          className={cn(
            "bg-sidebar text-sidebar-foreground fixed inset-y-0 left-0 z-50 flex w-(--sidebar-width) flex-col border-r transition-transform duration-200 ease-linear",
            // 显式 pe-auto：Radix 模态弹层把 body 置 pe:none 时面板不被继承拖成
            // 不可命中（否则面板内点击穿透到遮罩误关抽屉，见 overlayPressedAt 注释）
            "pointer-events-auto",
            // 阴影只在展开后加：关闭态紧贴屏幕左缘，阴影会渗出右缘形成暗边
            openMobile && "shadow-lg",
            openMobile ? "translate-x-0" : "-translate-x-full",
            className
          )}
          {...props}
        >
          <div className="flex h-full w-full flex-col">{children}</div>
        </div>
      </>
    )
  }

  return (
    <div
      className="group peer text-sidebar-foreground hidden md:block"
      data-state={state}
      data-collapsible={state === "collapsed" ? collapsible : ""}
      data-variant={variant}
      data-side={side}
      data-slot="sidebar"
    >
      {/* This is what handles the sidebar gap on desktop */}
      <div
        data-slot="sidebar-gap"
        ref={setDesktopGap}
        className={cn(
          "relative w-(--sidebar-width) bg-transparent transition-[width] duration-200 ease-linear",
          "group-data-[collapsible=offcanvas]:w-0",
          "group-data-[side=right]:rotate-180",
          variant === "floating" || variant === "inset"
            ? "group-data-[collapsible=icon]:w-[calc(var(--sidebar-width-icon)+(--spacing(4)))]"
            : "group-data-[collapsible=icon]:w-(--sidebar-width-icon)"
        )}
      />
      <div
        data-slot="sidebar-container"
        ref={setDesktopPanel}
        className={cn(
          "fixed inset-y-0 z-10 hidden h-svh w-(--sidebar-width) transition-[left,right,width] duration-200 ease-linear md:flex",
          side === "left"
            ? "left-0 group-data-[collapsible=offcanvas]:left-[calc(var(--sidebar-width)*-1)]"
            : "right-0 group-data-[collapsible=offcanvas]:right-[calc(var(--sidebar-width)*-1)]",
          // Adjust the padding for floating and inset variants.
          variant === "floating" || variant === "inset"
            ? "p-2 group-data-[collapsible=icon]:w-[calc(var(--sidebar-width-icon)+(--spacing(4))+2px)]"
            : "group-data-[collapsible=icon]:w-(--sidebar-width-icon) group-data-[side=left]:border-r group-data-[side=right]:border-l",
          className
        )}
        {...props}
      >
        <div
          data-sidebar="sidebar"
          data-slot="sidebar-inner"
          className="bg-sidebar group-data-[variant=floating]:border-sidebar-border flex h-full w-full flex-col group-data-[variant=floating]:rounded-lg group-data-[variant=floating]:border group-data-[variant=floating]:shadow-sm"
        >
          {children}
        </div>
      </div>
    </div>
  )
}

function SidebarTrigger({
  className,
  onClick,
  ...props
}: React.ComponentProps<typeof Button>) {
  const { toggleSidebar } = useSidebar()

  return (
    <Button
      data-sidebar="trigger"
      data-slot="sidebar-trigger"
      variant="ghost"
      size="icon"
      className={cn("size-7", "relative after:absolute after:-inset-2 desk:after:hidden", className)}
      onClick={(event) => {
        onClick?.(event)
        toggleSidebar()
      }}
      {...props}
    >
      <PanelLeftIcon />
      <span className="sr-only">Toggle Sidebar</span>
    </Button>
  )
}

function SidebarRail({ className, ...props }: React.ComponentProps<"button">) {
  const { toggleSidebar } = useSidebar()

  return (
    <button
      data-sidebar="rail"
      data-slot="sidebar-rail"
      aria-label="Toggle Sidebar"
      tabIndex={-1}
      onClick={toggleSidebar}
      title="Toggle Sidebar"
      className={cn(
        "hover:after:bg-sidebar-border absolute inset-y-0 z-20 hidden w-4 -translate-x-1/2 transition-all ease-linear group-data-[side=left]:-right-4 group-data-[side=right]:left-0 after:absolute after:inset-y-0 after:left-1/2 after:w-[2px] sm:flex",
        "in-data-[side=left]:cursor-w-resize in-data-[side=right]:cursor-e-resize",
        "[[data-side=left][data-state=collapsed]_&]:cursor-e-resize [[data-side=right][data-state=collapsed]_&]:cursor-w-resize",
        "hover:group-data-[collapsible=offcanvas]:bg-sidebar group-data-[collapsible=offcanvas]:translate-x-0 group-data-[collapsible=offcanvas]:after:left-full",
        "[[data-side=left][data-collapsible=offcanvas]_&]:-right-2",
        "[[data-side=right][data-collapsible=offcanvas]_&]:-left-2",
        className
      )}
      {...props}
    />
  )
}

function SidebarInset({ className, ...props }: React.ComponentProps<"main">) {
  return (
    <main
      data-slot="sidebar-inset"
      className={cn(
        "bg-background relative flex w-full flex-1 flex-col",
        "md:peer-data-[variant=inset]:m-2 md:peer-data-[variant=inset]:ml-0 md:peer-data-[variant=inset]:rounded-xl md:peer-data-[variant=inset]:shadow-sm md:peer-data-[variant=inset]:peer-data-[state=collapsed]:ml-2",
        className
      )}
      {...props}
    />
  )
}

function SidebarInput({
  className,
  ...props
}: React.ComponentProps<typeof Input>) {
  return (
    <Input
      data-slot="sidebar-input"
      data-sidebar="input"
      className={cn("bg-background h-8 w-full shadow-none", className)}
      {...props}
    />
  )
}

function SidebarHeader({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="sidebar-header"
      data-sidebar="header"
      className={cn("flex flex-col gap-2 p-2", className)}
      {...props}
    />
  )
}

function SidebarFooter({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="sidebar-footer"
      data-sidebar="footer"
      className={cn("flex flex-col gap-2 p-2", className)}
      {...props}
    />
  )
}

function SidebarSeparator({
  className,
  ...props
}: React.ComponentProps<typeof Separator>) {
  return (
    <Separator
      data-slot="sidebar-separator"
      data-sidebar="separator"
      className={cn("bg-sidebar-border mx-2 w-auto", className)}
      {...props}
    />
  )
}

function SidebarContent({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="sidebar-content"
      data-sidebar="content"
      className={cn(
        "flex min-h-0 flex-1 flex-col gap-2 overflow-auto group-data-[collapsible=icon]:overflow-hidden",
        className
      )}
      {...props}
    />
  )
}

function SidebarGroup({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="sidebar-group"
      data-sidebar="group"
      className={cn("relative flex w-full min-w-0 flex-col p-2", className)}
      {...props}
    />
  )
}

function SidebarGroupLabel({
  className,
  asChild = false,
  ...props
}: React.ComponentProps<"div"> & { asChild?: boolean }) {
  const Comp = asChild ? Slot.Root : "div"

  return (
    <Comp
      data-slot="sidebar-group-label"
      data-sidebar="group-label"
      className={cn(
        "text-sidebar-foreground/70 ring-sidebar-ring flex h-8 shrink-0 items-center rounded-md px-2 text-xs font-medium outline-hidden transition-[margin,opacity] duration-200 ease-linear focus-visible:ring-2 [&>svg]:size-4 [&>svg]:shrink-0",
        "group-data-[collapsible=icon]:-mt-8 group-data-[collapsible=icon]:opacity-0",
        className
      )}
      {...props}
    />
  )
}

function SidebarGroupAction({
  className,
  asChild = false,
  ...props
}: React.ComponentProps<"button"> & { asChild?: boolean }) {
  const Comp = asChild ? Slot.Root : "button"

  return (
    <Comp
      data-slot="sidebar-group-action"
      data-sidebar="group-action"
      className={cn(
        "text-sidebar-foreground ring-sidebar-ring hover:bg-sidebar-accent hover:text-sidebar-accent-foreground active:bg-sidebar-accent active:text-sidebar-accent-foreground active:opacity-70 absolute top-3.5 right-3 flex aspect-square w-5 items-center justify-center rounded-md p-0 outline-hidden transition-transform focus-visible:ring-2 [&>svg]:size-4 [&>svg]:shrink-0",
        // Increases the hit area of the button on mobile.
        "after:absolute after:-inset-2 desk:after:hidden",
        "group-data-[collapsible=icon]:hidden",
        className
      )}
      {...props}
    />
  )
}

function SidebarGroupContent({
  className,
  ...props
}: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="sidebar-group-content"
      data-sidebar="group-content"
      className={cn("w-full text-sm", className)}
      {...props}
    />
  )
}

function SidebarMenu({ className, ...props }: React.ComponentProps<"ul">) {
  return (
    <ul
      data-slot="sidebar-menu"
      data-sidebar="menu"
      className={cn("flex w-full min-w-0 flex-col gap-1", className)}
      {...props}
    />
  )
}

function SidebarMenuItem({ className, ...props }: React.ComponentProps<"li">) {
  return (
    <li
      data-slot="sidebar-menu-item"
      data-sidebar="menu-item"
      className={cn("group/menu-item relative", className)}
      {...props}
    />
  )
}

const sidebarMenuButtonVariants = cva(
  "peer/menu-button flex w-full items-center gap-2 overflow-hidden rounded-md p-2 text-left text-sm outline-hidden ring-sidebar-ring transition-[width,height,padding] hover:bg-sidebar-accent hover:text-sidebar-accent-foreground focus-visible:ring-2 active:bg-sidebar-accent active:text-sidebar-accent-foreground active:opacity-70 disabled:pointer-events-none disabled:opacity-50 group-has-data-[sidebar=menu-action]/menu-item:pr-8 aria-disabled:pointer-events-none aria-disabled:opacity-50 data-[active=true]:bg-sidebar-accent data-[active=true]:font-medium data-[active=true]:text-sidebar-accent-foreground data-[state=open]:hover:bg-sidebar-accent data-[state=open]:hover:text-sidebar-accent-foreground group-data-[collapsible=icon]:size-8! group-data-[collapsible=icon]:p-2! [&>span:last-child]:truncate [&>svg]:size-4 [&>svg]:shrink-0",
  {
    variants: {
      variant: {
        default: "hover:bg-sidebar-accent hover:text-sidebar-accent-foreground",
        outline:
          "bg-background shadow-[0_0_0_1px_hsl(var(--sidebar-border))] hover:bg-sidebar-accent hover:text-sidebar-accent-foreground hover:shadow-[0_0_0_1px_hsl(var(--sidebar-accent))]",
      },
      size: {
        default: "h-8 text-sm",
        sm: "h-7 text-xs",
        lg: "h-12 text-sm group-data-[collapsible=icon]:p-0!",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  }
)

function SidebarMenuButton({
  asChild = false,
  isActive = false,
  variant = "default",
  size = "default",
  tooltip,
  className,
  ...props
}: React.ComponentProps<"button"> & {
  asChild?: boolean
  isActive?: boolean
  tooltip?: string | React.ComponentProps<typeof TooltipContent>
} & VariantProps<typeof sidebarMenuButtonVariants>) {
  const Comp = asChild ? Slot.Root : "button"
  const { isMobile, state } = useSidebar()

  const button = (
    <Comp
      data-slot="sidebar-menu-button"
      data-sidebar="menu-button"
      data-size={size}
      data-active={isActive}
      className={cn(sidebarMenuButtonVariants({ variant, size }), className)}
      {...props}
    />
  )

  if (!tooltip) {
    return button
  }

  if (typeof tooltip === "string") {
    tooltip = {
      children: tooltip,
    }
  }

  return (
    <Tooltip>
      <TooltipTrigger asChild>{button}</TooltipTrigger>
      <TooltipContent
        side="right"
        align="center"
        hidden={state !== "collapsed" || isMobile}
        {...tooltip}
      />
    </Tooltip>
  )
}

function SidebarMenuAction({
  className,
  asChild = false,
  showOnHover = false,
  ...props
}: React.ComponentProps<"button"> & {
  asChild?: boolean
  showOnHover?: boolean
}) {
  const Comp = asChild ? Slot.Root : "button"

  return (
    <Comp
      data-slot="sidebar-menu-action"
      data-sidebar="menu-action"
      className={cn(
        "text-sidebar-foreground ring-sidebar-ring hover:bg-sidebar-accent hover:text-sidebar-accent-foreground active:bg-sidebar-accent active:text-sidebar-accent-foreground active:opacity-60 peer-hover/menu-button:text-sidebar-accent-foreground absolute top-1.5 right-1 flex aspect-square w-5 items-center justify-center rounded-md p-0 outline-hidden transition-transform focus-visible:ring-2 [&>svg]:size-4 [&>svg]:shrink-0",
        // Increases the hit area of the button on mobile.
        "after:absolute after:-inset-2 desk:after:hidden",
        "peer-data-[size=sm]/menu-button:top-1",
        "peer-data-[size=default]/menu-button:top-1.5",
        "peer-data-[size=lg]/menu-button:top-2.5",
        "group-data-[collapsible=icon]:hidden",
        showOnHover &&
          "peer-data-[active=true]/menu-button:text-sidebar-accent-foreground group-focus-within/menu-item:opacity-100 group-hover/menu-item:opacity-100 data-[state=open]:opacity-100 desk:opacity-0",
        className
      )}
      {...props}
    />
  )
}

function SidebarMenuBadge({
  className,
  ...props
}: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="sidebar-menu-badge"
      data-sidebar="menu-badge"
      className={cn(
        "text-sidebar-foreground pointer-events-none absolute right-1 flex h-5 min-w-5 items-center justify-center rounded-md px-1 text-xs font-medium tabular-nums select-none",
        "peer-hover/menu-button:text-sidebar-accent-foreground peer-data-[active=true]/menu-button:text-sidebar-accent-foreground",
        "peer-data-[size=sm]/menu-button:top-1",
        "peer-data-[size=default]/menu-button:top-1.5",
        "peer-data-[size=lg]/menu-button:top-2.5",
        "group-data-[collapsible=icon]:hidden",
        className
      )}
      {...props}
    />
  )
}

function SidebarMenuSkeleton({
  className,
  showIcon = false,
  ...props
}: React.ComponentProps<"div"> & {
  showIcon?: boolean
}) {
  // Random width between 50 to 90%.
  const width = React.useMemo(() => {
    return `${Math.floor(Math.random() * 40) + 50}%`
  }, [])

  return (
    <div
      data-slot="sidebar-menu-skeleton"
      data-sidebar="menu-skeleton"
      className={cn("flex h-8 items-center gap-2 rounded-md px-2", className)}
      {...props}
    >
      {showIcon && (
        <Skeleton
          className="size-4 rounded-md"
          data-sidebar="menu-skeleton-icon"
        />
      )}
      <Skeleton
        className="h-4 max-w-(--skeleton-width) flex-1"
        data-sidebar="menu-skeleton-text"
        style={
          {
            "--skeleton-width": width,
          } as React.CSSProperties
        }
      />
    </div>
  )
}

function SidebarMenuSub({ className, ...props }: React.ComponentProps<"ul">) {
  return (
    <ul
      data-slot="sidebar-menu-sub"
      data-sidebar="menu-sub"
      className={cn(
        "border-sidebar-border mx-3.5 flex min-w-0 translate-x-px flex-col gap-1 border-l px-2.5 py-0.5",
        "group-data-[collapsible=icon]:hidden",
        className
      )}
      {...props}
    />
  )
}

function SidebarMenuSubItem({
  className,
  ...props
}: React.ComponentProps<"li">) {
  return (
    <li
      data-slot="sidebar-menu-sub-item"
      data-sidebar="menu-sub-item"
      className={cn("group/menu-sub-item relative", className)}
      {...props}
    />
  )
}

function SidebarMenuSubButton({
  asChild = false,
  size = "md",
  isActive = false,
  className,
  ...props
}: React.ComponentProps<"a"> & {
  asChild?: boolean
  size?: "sm" | "md"
  isActive?: boolean
}) {
  const Comp = asChild ? Slot.Root : "a"

  return (
    <Comp
      data-slot="sidebar-menu-sub-button"
      data-sidebar="menu-sub-button"
      data-size={size}
      data-active={isActive}
      className={cn(
        "text-sidebar-foreground ring-sidebar-ring hover:bg-sidebar-accent hover:text-sidebar-accent-foreground active:bg-sidebar-accent active:text-sidebar-accent-foreground active:opacity-70 [&>svg]:text-sidebar-accent-foreground flex h-7 min-w-0 -translate-x-px items-center gap-2 overflow-hidden rounded-md px-2 outline-hidden focus-visible:ring-2 disabled:pointer-events-none disabled:opacity-50 aria-disabled:pointer-events-none aria-disabled:opacity-50 [&>span:last-child]:truncate [&>svg]:size-4 [&>svg]:shrink-0",
        "data-[active=true]:bg-sidebar-accent data-[active=true]:text-sidebar-accent-foreground",
        size === "sm" && "text-xs",
        size === "md" && "text-sm",
        "group-data-[collapsible=icon]:hidden",
        className
      )}
      {...props}
    />
  )
}

export {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupAction,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarInput,
  SidebarInset,
  SidebarMenu,
  SidebarMenuAction,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarMenuSkeleton,
  SidebarMenuSub,
  SidebarMenuSubButton,
  SidebarMenuSubItem,
  SidebarProvider,
  SidebarRail,
  SidebarSeparator,
  SidebarTrigger,
  useSidebar,
}
