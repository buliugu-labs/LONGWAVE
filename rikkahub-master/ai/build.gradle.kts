import org.jetbrains.kotlin.gradle.tasks.KotlinCompile

plugins {
    id("rikkahub.jvm.library")
    alias(libs.plugins.kotlin.serialization)
}

tasks.withType<KotlinCompile>().configureEach {
    compilerOptions.optIn.add("kotlin.uuid.ExperimentalUuidApi")
    compilerOptions.optIn.add("kotlin.time.ExperimentalTime")
}

dependencies {
    implementation(project(":common"))

    // okhttp
    api(libs.okhttp)
    api(libs.okhttp.sse)
    api(libs.okhttp.logging)

    // kotlinx
    api(libs.kotlinx.serialization.json)
    api(libs.kotlinx.coroutines.core)
    api(libs.kotlinx.datetime)

    // 图片处理（Windows 移植：替代 android.graphics.Bitmap / ExifInterface）
    implementation(libs.metadata.extractor)
    runtimeOnly(libs.imageio.webp)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
}
