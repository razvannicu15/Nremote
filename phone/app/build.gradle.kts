import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "ro.noraz.nremote"
    compileSdk = 36
    defaultConfig {
        applicationId = "ro.noraz.nremote"
        minSdk = 30
        targetSdk = 36
        versionCode = (System.getenv("NREMOTE_BUILD") ?: "1").toInt()
        versionName = System.getenv("NREMOTE_VERSION") ?: "0.3.0"
    }
    buildTypes {
        // Signed afterwards by tool/release.py, with the key that never leaves GitHub.
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures { compose = true }
    packaging { jniLibs { useLegacyPackaging = true } }
    lint { checkReleaseBuilds = false }
}

kotlin { compilerOptions { jvmTarget = JvmTarget.JVM_17 } }

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.06.01"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.10.1")
}
