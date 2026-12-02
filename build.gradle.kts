// 根工程只做聚合：sync-server 是自包含的应用模块（将来打包 msi/容器的对象）
plugins {
    alias(libs.plugins.kotlin.jvm) apply false
    alias(libs.plugins.kotlin.serialization) apply false
}

allprojects {
    group = "me.rerere.rikkasync"
    version = "1.0.0"
}
