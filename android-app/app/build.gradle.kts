plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

android {
    namespace = "com.soubhagyajit.awa"
    compileSdk {
        version = release(37) {
            minorApiLevel = 1
        }
    }

    defaultConfig {
        applicationId = "ru.relabsov.zekam"
        minSdk = 26
        targetSdk = 37
        versionCode = 5
        versionName = "1.3"
        resValue("string", "app_name", "Zekam")
        buildConfigField("boolean", "ZEKAM_DEBUG", "false")
    }

    signingConfigs {
        create("release") {
            storeFile = file(System.getenv("ZEKAM_KEYSTORE_PATH") ?: "release.jks")
            storePassword = System.getenv("ZEKAM_KEYSTORE_PASSWORD") ?: ""
            keyAlias = System.getenv("ZEKAM_KEY_ALIAS") ?: "zekam"
            keyPassword = System.getenv("ZEKAM_KEY_PASSWORD") ?: ""
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        create("diag") {
            initWith(getByName("release"))
            applicationIdSuffix = ".debug"
            resValue("string", "app_name", "Zekam Debug")
            buildConfigField("boolean", "ZEKAM_DEBUG", "true")
            signingConfig = signingConfigs.getByName("release")
            matchingFallbacks += listOf("release")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
    buildFeatures {
        compose = true
        buildConfig = true
        resValues = true
    }
}

dependencies {
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.lifecycle:lifecycle-service:2.8.7")

    implementation("io.ktor:ktor-server-core:3.5.1")
    implementation("io.ktor:ktor-server-cio:3.5.1")
    implementation("io.ktor:ktor-server-content-negotiation:3.5.1")
    implementation("io.ktor:ktor-serialization-kotlinx-json:3.5.1")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json")
    implementation("io.ktor:ktor-server-cors:3.5.1")

    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.graphics)
    implementation(libs.androidx.compose.material3)
}

