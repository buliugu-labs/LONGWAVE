plugins {
    id("rikkahub.jvm.library")
    alias(libs.plugins.kotlin.serialization)
}

dependencies {
    api(libs.okhttp)

    implementation(libs.kotlinx.coroutines.core)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.ktor.server.core)
    implementation(libs.ktor.server.cio)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
}
