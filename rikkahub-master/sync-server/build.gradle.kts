plugins {
    id("rikkahub.jvm.library")
    alias(libs.plugins.kotlin.serialization)
    application
}

application {
    applicationName = "rikka-sync"
    mainClass.set("me.rerere.syncserver.MainKt")
}

dependencies {
    // 独立模块：不依赖 :core，将来单独立项打包（MSI/容器/WebUI）
    implementation(libs.ktor.server.core)
    implementation(libs.ktor.server.cio)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.slf4j.simple)

    testImplementation(libs.junit)
    testImplementation(libs.ktor.server.test.host)
    testImplementation(libs.kotlinx.coroutines.test)
}
