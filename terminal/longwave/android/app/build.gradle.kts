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
        versionCode = 2
        versionName = "1.2.4-bate"
        // 目前只交叉编译 arm64-v8a（cargo-ndk -t arm64-v8a）
        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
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
