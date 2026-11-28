import org.jetbrains.kotlin.gradle.tasks.KotlinCompile

plugins {
    id("rikkahub.jvm.library")
    alias(libs.plugins.kotlin.serialization)
}

tasks.withType<KotlinCompile>().configureEach {
    compilerOptions.optIn.add("kotlin.uuid.ExperimentalUuidApi")
    compilerOptions.optIn.add("kotlin.time.ExperimentalTime")
    compilerOptions.optIn.add("kotlinx.coroutines.ExperimentalCoroutinesApi")
}

dependencies {
    implementation(project(":ai"))
    implementation(project(":common"))
    implementation(libs.okhttp)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.kotlinx.coroutines.core)
    api(libs.jsoup)
    // jsoup 1.19+ 的方法签名带 @Nullable(jspecify)，JVM 模块编译时必须可见，否则报 MISSING_DEPENDENCY_IN_INFERRED_TYPE_ANNOTATION
    compileOnly("org.jspecify:jspecify:1.0.0")
    implementation(libs.quickjs.jvm)
    implementation(libs.slf4j.api)
    testImplementation(libs.junit)
}
