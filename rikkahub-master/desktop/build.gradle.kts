import org.jetbrains.kotlin.gradle.tasks.KotlinCompile

plugins {
    id("rikkahub.jvm.library")
    application
}

application {
    mainClass.set("me.rerere.rikkahub.desktop.MainKt")
}

project.version = "1.1.0"

tasks.withType<KotlinCompile>().configureEach {
    compilerOptions.optIn.add("kotlin.uuid.ExperimentalUuidApi")
    compilerOptions.optIn.add("kotlin.time.ExperimentalTime")
}

dependencies {
    // 数据层 + WebApi（:web 的 api 已带 :core）
    implementation(project(":web"))
    implementation(libs.kotlinx.coroutines.core)
    implementation(libs.okhttp)
    // DesktopApp 组装 PebbleEngine（core 的 TemplateTransformer 要）
    implementation(libs.pebble)
    // 开发/调试时把 SLF4J 事件打到 stdout（Ktor 引擎异常不再被 NOP 吞掉）
    runtimeOnly(libs.slf4j.simple)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
}

// ---- 打包（Windows app-image，免安装者 WiX）----
// jpackage 只带最小 runtime；AWT 托盘/剪贴板要 java.desktop，DataStore/RMI 边缘要 naming/management。
// 路径全部在配置期解析成纯字符串/文件，兼容 Gradle configuration cache。
val jdkBin = System.getProperty("java.home") + "/bin/"
val buildRoot = layout.buildDirectory.get().asFile
val runtimeDirFile = File(buildRoot, "jpackage/runtime")
val imageOutDirFile = File(buildRoot, "jpackage/image")
val distLibDirFile = File(buildRoot, "install/desktop/lib")

val jlinkRuntime = tasks.register<Exec>("jlinkRuntime") {
    group = "distribution"
    description = "jlink 最小 JRE runtime 给 jpackage 用"
    notCompatibleWithConfigurationCache("shells out to jlink")
    val modules = listOf(
        "java.base", "java.desktop", "java.naming", "java.management",
        "java.sql", "java.logging", "java.net.http", "jdk.unsupported", "jdk.crypto.ec",
    )
    doFirst { runtimeDirFile.deleteRecursively() }
    commandLine(
        jdkBin + "jlink",
        "--add-modules", modules.joinToString(","),
        "--bind-services",
        "--strip-debug", "--no-header-files", "--no-man-pages",
        "--output", runtimeDirFile.absolutePath,
    )
}

// 种子工具：往真实数据目录灌局域网 provider（应用未运行时执行）
tasks.register<JavaExec>("seedTool") {
    group = "application"
    description = "Seed a LAN OpenAI-compatible provider into desktop settings."
    mainClass.set("me.rerere.rikkahub.desktop.SeedToolKt")
    classpath = sourceSets["main"].runtimeClasspath
    val seedArgs = (project.findProperty("seedArgs") as String?)
        ?.takeIf { it.isNotBlank() }
        ?.split(" ")
        ?: listOf("--base-url=http://192.168.1.21:8080/v1")
    args(seedArgs)
}

tasks.register<Exec>("jpackageImage") {
    group = "distribution"
    description = "jpackage 出 RikkaHub.exe app-image（需先 :web:buildWebUi 带上前端）"
    dependsOn("installDist", jlinkRuntime, ":web:buildWebUi")
    notCompatibleWithConfigurationCache("shells out to jlink/jpackage")
    doFirst { imageOutDirFile.deleteRecursively() }
    commandLine(
        jdkBin + "jpackage",
        "--type", "app-image",
        "--name", "RikkaHub",
        "--input", distLibDirFile.absolutePath,
        "--main-jar", "desktop-${project.version}.jar",
        "--main-class", "me.rerere.rikkahub.desktop.MainKt",
        "--app-version", "${project.version}",
        "--runtime-image", runtimeDirFile.absolutePath,
        "--dest", imageOutDirFile.absolutePath,
        "--java-options", "-Dfile.encoding=UTF-8",
    )
}
