plugins {
    id("rikkahub.jvm.library")
}

dependencies {
    // Windows 移植：org.xmlpull.v1 在 Android 上由 framework 提供，JVM 需显式依赖
    api(libs.xmlpull)
    implementation(libs.kxml2)

    testImplementation(libs.junit)
}
