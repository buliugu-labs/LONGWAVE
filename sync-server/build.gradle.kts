import java.io.File as JFile

plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.kotlin.serialization)
    application
}

kotlin {
    jvmToolchain(21)
}

application {
    applicationName = "rikka-sync"
    mainClass.set("me.rerere.syncserver.MainKt")
    applicationDefaultJvmArgs = listOf("-Dfile.encoding=UTF-8")
}

dependencies {
    implementation(libs.ktor.server.core)
    implementation(libs.ktor.server.cio)
    implementation(libs.ktor.server.compression)
    implementation(libs.ktor.server.content.negotiation)
    implementation(libs.ktor.serialization.kotlinx.json)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.kotlinx.coroutines.core)
    implementation(libs.jbcrypt)
    implementation(libs.slf4j.simple)

    testImplementation(libs.junit)
    testImplementation(libs.ktor.server.test.host)
    testImplementation(libs.kotlinx.coroutines.test)
}

tasks.test {
    useJUnit()
}

// ---------------------------------------------------------------------------
// jpackage 打包（对齐 rikkahub 桌面线的配方：先 installDist，再喂给 jpackage）
//   gradlew :sync-server:jpackageImage --no-configuration-cache -> build/dist/RikkaSync/  (app-image)
//   gradlew :sync-server:jpackageMsi   --no-configuration-cache -> build/dist/RikkaSync.msi (需要 WiX toolset)
// ---------------------------------------------------------------------------

abstract class JPackageImage : DefaultTask() {
    @get:Input abstract val packageType: org.gradle.api.provider.Property<String>

    @TaskAction
    fun run() {
        val libDir = project.layout.projectDirectory.dir("build/install/rikka-sync/lib").asFile
        val mainJar = libDir.listFiles()
            ?.firstOrNull { (it.name.startsWith("rikka-sync") || it.name.startsWith("sync-server")) && it.name.endsWith(".jar") }
            ?: error("run installDist first (no app jar in $libDir)")
        val dest = project.layout.buildDirectory.dir("dist").get().asFile
        dest.mkdirs()
        if (packageType.get() == "app-image") {
            dest.deleteRecursively() // app-image 目录存在时 jpackage 报错，先清掉
        }
        val args = mutableListOf(
            "jpackage",
            "--type", packageType.get(),
            "--name", "RikkaSync",
            "--app-version", project.version.toString(),
            "--input", libDir.absolutePath,
            "--main-jar", mainJar.name,
            "--main-class", "me.rerere.syncserver.MainKt",
            "--dest", dest.absolutePath,
            "--vendor", "RikkaHub",
            "--description", "RikkaHub data sync server (WebDAV subset)",
            "--java-options", "-Dfile.encoding=UTF-8",
        )
        args += if (packageType.get() == "msi") {
            listOf("--win-console", "--win-dir-chooser", "--win-shortcut", "--win-menu")
        } else {
            listOf("--win-console")
        }
        project.logger.lifecycle("running: " + args.joinToString(" "))
        val proc = ProcessBuilder(args).redirectErrorStream(true).start()
        proc.inputStream.bufferedReader().forEachLine { project.logger.lifecycle(it) }
        val code = proc.waitFor()
        if (code != 0) error("jpackage failed with exit code $code")
    }
}

tasks.register<JPackageImage>("jpackageImage") {
    notCompatibleWithConfigurationCache("jpackage")
    dependsOn(tasks.installDist)
    packageType.set("app-image")
}

tasks.register<JPackageImage>("jpackageMsi") {
    notCompatibleWithConfigurationCache("jpackage")
    dependsOn("jpackageImage")
    packageType.set("msi")
}
