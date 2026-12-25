// Pluto on Android: the Compose app over the Rust core (frozen/crates/pluto-ffi).
// `preBuild` builds the core for the ABI asked (`-Pabi=x86_64` for the
// emulator, arm64-v8a by default) with cargo-ndk and generates its Kotlin
// bindings with UniFFI. Run it in `nix develop .#mobile`.

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val repo = rootDir.parentFile
// The Rust core's workspace; its builds go to the repository's target/ (.cargo/config.toml).
val workspace = File(repo, "frozen")
val abi = (findProperty("abi") as String?) ?: "arm64-v8a"
val rustLibs = layout.buildDirectory.dir("rust/jniLibs")
val bindings = layout.buildDirectory.dir("generated/uniffi")

android {
    namespace = "app.pluto.mobile"
    compileSdk = 37
    // The SDK comes from the Nix shell (flake.nix), read-only.
    buildToolsVersion = "37.0.0"
    defaultConfig {
        applicationId = "app.pluto.mobile"
        minSdk = 28
        targetSdk = 37
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += abi }
    }
    buildTypes {
        getByName("release") {
            // Signed with Gradle's debug key, for installing by hand; a
            // published build needs its own key.
            signingConfig = signingConfigs.getByName("debug")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    sourceSets {
        getByName("main") {
            jniLibs.directories += rustLibs.get().asFile.path
            kotlin.directories += bindings.get().asFile.path
            // The open source notice (notice.gradle.kts).
            assets.directories += layout.buildDirectory.dir("generated/notice/assets").get().asFile.path
        }
    }
}

kotlin { jvmToolchain(17) }

// The core's records and enums never change once built: Compose may skip
// what did not change (compose-stability.conf).
composeCompiler {
    stabilityConfigurationFiles.add(layout.projectDirectory.file("compose-stability.conf"))
}

val cargoRelease = !gradle.startParameter.taskNames.any { it.contains("Debug") }

val buildCore by tasks.registering(Exec::class) {
    description = "Builds the Rust core for $abi."
    workingDir = workspace
    val args = mutableListOf("cargo", "ndk", "-t", abi, "-P", "28", "-o", rustLibs.get().asFile.path, "build", "-p", "pluto-ffi")
    if (cargoRelease) args += "--release"
    commandLine(args)
}

val generateBindings by tasks.registering(Exec::class) {
    description = "Generates the core's Kotlin bindings."
    dependsOn(buildCore)
    workingDir = workspace
    val profile = if (cargoRelease) "release" else "debug"
    val target = if (abi == "x86_64") "x86_64-linux-android" else "aarch64-linux-android"
    commandLine(
        "cargo", "run", "-q", "-p", "uniffi-bindgen", "--", "generate",
        "--library", File(repo, "target/$target/$profile/libpluto_ffi.so").path,
        "--language", "kotlin", "--no-format",
        "--out-dir", bindings.get().asFile.path,
    )
}

tasks.named("preBuild") { dependsOn(generateBindings) }

dependencies {
    val bom = platform("androidx.compose:compose-bom:2026.09.00")
    implementation(bom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.animation:animation")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.0")
    implementation("androidx.core:core-ktx:1.19.1")
    implementation("androidx.core:core-splashscreen:1.2.0")
    // Installs the app's startup profile (src/main/baseline-prof.txt).
    implementation("androidx.profileinstaller:profileinstaller:1.4.1")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // The scanner of pairing codes (docs/adr/0105): the camera's picture, and what reads it.
    val camerax = "1.7.0"
    implementation("androidx.camera:camera-camera2:$camerax")
    implementation("androidx.camera:camera-lifecycle:$camerax")
    implementation("androidx.camera:camera-compose:$camerax") {
        // Guava's annotations for a checker (MIT): nothing reads them when the app runs.
        exclude(group = "org.checkerframework")
    }
    implementation("com.google.zxing:core:3.6.0")
    debugImplementation("androidx.compose.ui:ui-tooling")
    testImplementation("junit:junit:4.13.2")
}

apply(from = "notice.gradle.kts")
