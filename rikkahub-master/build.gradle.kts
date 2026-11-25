// Top-level build file where you can add configuration options common to all sub-projects/modules.
// Windows 移植（A 方案）一期：只构建 JVM 模块，Android 相关插件声明保留备查。
plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.kotlin.compose) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.ksp) apply false
    alias(libs.plugins.google.services) apply false
    alias(libs.plugins.firebase.crashlytics) apply false
    alias(libs.plugins.android.test) apply false
    alias(libs.plugins.baselineprofile) apply false
    // spotless 依赖 git origin/master 做 ratchet 检查，移植仓库没有远端，一期禁用
    // alias(libs.plugins.spotless)
}

// spotless {
//     ratchetFrom("origin/master")
//     ... 原配置见上游仓库 ...
// }
