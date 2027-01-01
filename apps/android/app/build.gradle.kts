plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "co.devia.om"
    // Android 17, second update: the Compose libraries ask for it.
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "co.devia.om"
        // Android 10: the first where an app adds a photograph to the
        // gallery without asking for permission over all of it.
        minSdk = 29
        targetSdk = 37
        // Android only replaces an app with a build whose number is higher,
        // and so does any store. CI numbers its builds; a build made by
        // hand is number 1.
        val build = providers.environmentVariable("OM_BUILD_NUMBER").orNull?.toIntOrNull() ?: 1
        versionCode = build
        versionName = "0.1.$build"
        // The server the app talks to. The end-to-end tests build the app
        // with -Pom.server naming one of their own (ADR 0041).
        val server = providers.gradleProperty("om.server").getOrElse("https://om.devia.co")
        buildConfigField("String", "SERVER", "\"$server\"")
        // Whether a video is played by a stand-in that needs no network.
        buildConfigField("boolean", "STAND_IN_PLAYER", "false")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            // The two the core is compiled for: phones, and the emulator.
            abiFilters += setOf("arm64-v8a", "x86_64")
        }
    }

    // The key that signs the builds people install is made by Terraform and
    // handed to CI (ADR 0047). Without it, as on a developer's machine, the
    // build is signed with that machine's own debug key, as Android does.
    val keystore = providers.environmentVariable("OM_KEYSTORE").orNull
    if (keystore != null) {
        signingConfigs {
            create("om") {
                storeFile = file(keystore)
                storeType = "pkcs12"
                storePassword = providers.environmentVariable("OM_KEYSTORE_PASSWORD").get()
                keyAlias = "om"
                keyPassword = providers.environmentVariable("OM_KEYSTORE_PASSWORD").get()
            }
        }
    }
    val signing = signingConfigs.getByName(if (keystore != null) "om" else "debug")

    buildTypes {
        getByName("debug") {
            signingConfig = signing
        }
        // The build people install (ADR 0050): what the app does not use is
        // left out, and it cannot be inspected with a debugger.
        getByName("release") {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signing
        }
        // The release build with nothing left out, for the end-to-end tests
        // (ADR 0064). The tests run inside the app and use its libraries;
        // in the shrunk build those are gone or renamed, and the tests died
        // before their first step.
        create("journey") {
            initWith(getByName("release"))
            isMinifyEnabled = false
            isShrinkResources = false
            matchingFallbacks += "release"
            // The journey depends on nothing outside the emulator.
            buildConfigField("boolean", "STAND_IN_PLAYER", "true")
        }
    }
    testBuildType = "journey"

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    lint {
        // Warnings fail the build too, so that none is left to pile up.
        warningsAsErrors = true
        // Each asks for an upgrade or a library; versions are raised on
        // purpose (see gradle/libs.versions.toml).
        disable += setOf("GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion", "UseKtx")
    }

    sourceSets {
        // The Kotlin code that calls the core, written by build-core.sh.
        getByName("main").kotlin.srcDir("src/core/kotlin")
    }
}

// The shared core (ADR 0039) is compiled for Android, and the Kotlin code
// that calls it is written, before anything here is compiled.
val buildCore by tasks.registering(Exec::class) {
    workingDir = rootDir
    commandLine("./build-core.sh")
    inputs.dir(rootDir.resolve("../../core/src"))
    inputs.file(rootDir.resolve("../../core/Cargo.lock"))
    inputs.file(rootDir.resolve("build-core.sh"))
    inputs.file(rootDir.resolve("../../core/uniffi.toml"))
    outputs.dir(layout.projectDirectory.dir("src/main/jniLibs"))
    outputs.dir(layout.projectDirectory.dir("src/core/kotlin"))
}

tasks.named("preBuild") {
    dependsOn(buildCore)
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.material3)
    implementation(libs.compose.ui)
    implementation(libs.activity.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.coroutines.android)
    implementation(variantOf(libs.jna) { artifactType("aar") })

    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test)
    androidTestImplementation(libs.test.runner)
    androidTestImplementation(libs.test.junit)
}
