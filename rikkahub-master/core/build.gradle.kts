plugins {
    id("rikkahub.jvm.library")
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.ksp)
}

ksp {
    arg("room.schemaLocation", "$projectDir/schemas")
}

dependencies {
    api(project(":ai"))
    api(project(":mediagen"))
    api(project(":search"))
    // RequestLoggingInterceptor 用 common 的 Logging；document 给 DocumentAsPromptTransformer 解析附件
    api(project(":common"))
    api(project(":document"))
    // McpManager/McpOAuthCoordinator：loopback 回调服务器 + OAuth 客户端 + 系统浏览器授权
    api(project(":oauth"))

    // MCP SDK fork 带 standard-jvm 产物（jvmRuntimeElements-published），可直接在 JVM 使用
    api(libs.modelcontextprotocol.kotlin.sdk)
    implementation(libs.ktor.client.core)
    implementation(libs.ktor.client.okhttp)
    implementation(libs.ktor.client.content.negotiation)
    implementation(libs.ktor.serialization.kotlinx.json)

    // Room3（包名 androidx.room3.*，见 tools/room3-probe README 的迁移注意）
    api(libs.androidx.room3.runtime)
    ksp(libs.androidx.room3.compiler)
    // BundledSQLiteDriver：jar 内嵌 windows_x64/sqliteJni.dll，支持 FTS5
    implementation(libs.androidx.sqlite.bundled.jvm)

    api(libs.kotlinx.coroutines.core)
    api(libs.kotlinx.serialization.json)
    api(libs.kotlinx.datetime)
    // datastore 1.3.0 是 KMP 库，JVM 变体直接可用（PreferencesStore 用）
    api(libs.androidx.datastore.preferences)
    // MemoryFile/SkillFrontmatterParser 的 frontmatter 解析
    implementation(libs.snakeyaml)
    // TemplateTransformer 的 Pebble 模板引擎
    implementation(libs.pebble)
    // StringUtils 的 HTML 实体反转义
    implementation(libs.commons.text)
    // JavascriptTool 的 QuickJS 引擎（Maven Central 有 jvm 变体 1.0.15，见待验证点 4）
    implementation(libs.quickjs.jvm)

    testImplementation(libs.junit)
}

kotlin {
    compilerOptions {
        // ThinkTagTransformer 等用 kotlin.time.Clock/Instant（与 :ai 模块保持一致）
        optIn.add("kotlin.time.ExperimentalTime")
    }
}
