plugins {
    id("com.android.application")
}

android {
    namespace = "com.buliugu.longwave"
    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }

    defaultConfig {
        applicationId = "com.buliugu.longwave"
        minSdk = 26
        targetSdk = 37
        versionCode = 10
        versionName = "1.9.19"
        // 目前只交叉编译 arm64-v8a（cargo-ndk -t arm64-v8a）
        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // 正式包仍用 debug key 签名：仓库暂无 release keystore，换签名密钥会让
            // 所有存量安装无法覆盖升级（须卸载重装+重登录）。待有正式 keystore
            // （含异地备份方案）再切换并公告一次性迁移。
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    buildFeatures {
        // MainActivity 用 BuildConfig.DEBUG 决定要不要开 WebView 远程调试
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
