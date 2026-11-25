pluginManagement {
    includeBuild("build-logic")

    repositories {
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

// Android 专属，移植一期不参与构建（保留备查）：
// include(":app")
// include(":speech")
// include(":material3")
// include(":ui")
// include(":workspace")
// include(":terminal")
// include(":app:baselineprofile")
