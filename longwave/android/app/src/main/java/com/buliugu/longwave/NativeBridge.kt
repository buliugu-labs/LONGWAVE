package com.buliugu.longwave

/**
 * lw-server 的 JNI 桥。so 名 = liblw_android.so（crate lw-android）。
 *
 * 安卓禁 exec 侧车二进制，服务器以库形态进壳进程；数据布局对齐桌面版：
 *   <dataDir>/settings.json  <dataDir>/longwave.sqlite  <dataDir>/files/
 */
object NativeBridge {
    init {
        System.loadLibrary("lw_android")
    }

    /** 起服（幂等）。返回实际端口；失败抛 RuntimeException。 */
    external fun nativeStart(dataDir: String, staticDir: String): Int

    /** 优雅停服（调试用；正常退出靠进程死亡）。 */
    external fun nativeStop()
}
