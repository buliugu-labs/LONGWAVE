// Longwave Android 壳：版本与 rikkahub-master 主工程对齐（AGP 9.4.0 / Gradle 9.6），
// 复用本机已缓存的依赖与 wrapper 发行版。
// 注意：AGP 9.0+ 内置 Kotlin 支持，不再需要 org.jetbrains.kotlin.android 插件
// （rikkahub 主工程同样只用 android.application + 个别 Kotlin 子插件）。
plugins {
    id("com.android.application") version "9.4.0" apply false
}
