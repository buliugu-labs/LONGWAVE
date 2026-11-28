pluginManagement {
    includeBuild("build-logic")

    repositories {
        // 国内网络优先走阿里云镜像，回退官方源
        maven("https://maven.aliyun.com/repository/public")
        maven("https://maven.aliyun.com/repository/google")
        maven("https://maven.aliyun.com/repository/gradle-plugin")
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
        maven("https://repo.itextsupport.com/android")
    }
    resolutionStrategy {
        eachPlugin {
            if (requested.id.id == "io.objectbox") {
                useModule("io.objectbox:objectbox-gradle-plugin:${requested.version}")
            }
        }
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        // 国内网络优先走阿里云镜像，回退官方源
        maven("https://maven.aliyun.com/repository/public")
        maven("https://maven.aliyun.com/repository/google")
        google()
        mavenCentral()
        maven("https://jitpack.io")
        mavenLocal()
    }
}

rootProject.name = "rikkahub"

// Windows 移植（A 方案）：第一期只纳入可 JVM 化的模块，Android 专属模块暂不参与构建。
include(":ai")
include(":search")
include(":common")
include(":document")
include(":web")
include(":mediagen")
include(":oauth")
// Windows 移植：app 数据层抽取（JVM）
include(":core")
// Windows 移植：桌面壳（Ktor 起服 + 浏览器窗口 + 托盘）
include(":desktop")
// Rikka 专用 WebDAV 后端（实时同步的对端服务器；先做测试框架，后续补 WebUI/MSI/容器）
include(":sync-server")

// Android 专属，移植一期不参与构建（保留备查）：
// include(":app")
// include(":speech")
// include(":material3")
// include(":ui")
// include(":workspace")
// include(":terminal")
// include(":app:baselineprofile")
