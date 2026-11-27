package me.rerere.rikkahub.utils

// Windows 移植：app 模块原来用 android.util.Log，ai 模块的 Log 是 internal 不可复用。
// core 先给一个最小实现（stdout），桌面壳接日志系统时替换此处。
// :web 模块也用这个，所以是 public。
object Log {
    fun d(tag: String, message: String) = println("D/$tag: $message")

    fun i(tag: String, message: String) = println("I/$tag: $message")

    fun w(tag: String, message: String) = println("W/$tag: $message")

    fun w(tag: String, message: String, error: Throwable?) = println("W/$tag: $message ($error)")

    fun e(tag: String, message: String) = System.err.println("E/$tag: $message")

    fun e(tag: String, message: String, error: Throwable?) = System.err.println("E/$tag: $message ($error)")
}
