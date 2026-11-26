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

    testImplementation(libs.junit)
}
