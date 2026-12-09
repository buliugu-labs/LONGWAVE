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
        versionCode = 1
        versionName = "1.0.0"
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
        // Assets.kt 用 BuildConfig.VERSION_* 做静态资源版本标记
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
