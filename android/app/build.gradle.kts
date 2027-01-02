import com.android.build.api.dsl.ApplicationBuildType

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.licensee)
}

val repository = rootProject.layout.projectDirectory.dir("..")
val appVersion = AppVersion(providers.fileContents(rootProject.layout.projectDirectory.file("VERSION")).asText.get())

val (platformMajor, platformMinor) = libs.versions.compileSdk.get().split(".").map(String::toInt)

val phoneAbi = "arm64-v8a"
val emulatorAbi = "x86_64"

// Only in the maintainer's own Gradle settings; without them the release stays unsigned.
val releaseKeyFile = providers.gradleProperty("denonControlKeystoreFile")

android {
    namespace = "io.github.varitras.denoncontrol"
    compileSdk {
        version = release(platformMajor) { minorApiLevel = platformMinor }
    }
    ndkVersion = libs.versions.ndk.get()

    defaultConfig {
        applicationId = "io.github.varitras.denoncontrol"
        minSdk = libs.versions.minSdk.get().toInt()
        targetSdk = libs.versions.targetSdk.get().toInt()
        versionCode = appVersion.code
        versionName = appVersion.name
        manifestPlaceholders["appLabel"] = "Denon Control"
    }

    val releaseKey = releaseKeyFile.map { file ->
        signingConfigs.create("release") {
            storeFile = file(file)
            storePassword = providers.gradleProperty("denonControlKeystorePassword").get()
            keyAlias = providers.gradleProperty("denonControlKeyAlias").get()
            keyPassword = providers.gradleProperty("denonControlKeyPassword").get()
        }
    }

    // Beside the released app, never in its place.
    fun ApplicationBuildType.installsAsTestApp() {
        applicationIdSuffix = ".test"
        manifestPlaceholders["appLabel"] = "Denon Control Test"
        signingConfig = signingConfigs.getByName("debug")
        ndk.abiFilters += listOf(phoneAbi, emulatorAbi)
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "keep-rules.pro")
            signingConfig = releaseKey.orNull
            ndk.abiFilters += phoneAbi
        }
        create("preview") {
            initWith(getByName("release"))
            installsAsTestApp()
        }
        debug { installsAsTestApp() }
    }

    buildFeatures.compose = true

    androidResources {
        generateLocaleConfig = true
        localeFilters += listOf("en", "de")
    }

    lint {
        warningsAsErrors = true
        // Dependabot looks for newer versions; here they would turn an unchanged state red.
        disable += listOf("GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion", "OldTargetApi")
        // The release is built for arm64 only, which leaves out Chromebooks with other processors.
        disable += "ChromeOsAbiSupport"
    }

    testOptions.unitTests.isIncludeAndroidResources = true
}

kotlin {
    compilerOptions.allWarningsAsErrors = true
}

licensee {
    allow("Apache-2.0")
    allowDependency("org.rustls", "rustls-platform-verifier", libs.versions.rustlsPlatformVerifier.get()) {
        because("its package names none; the project's own licence is MIT or Apache-2.0")
    }
    bundleAndroidAsset = true
}

val ktlint = configurations.create("ktlint")

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.compose.material.icons)
    implementation(libs.activity.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.coroutines.android)
    implementation(variantOf(libs.jna) { artifactType("aar") })
    implementation(variantOf(libs.rustls.platform.verifier) { artifactType("aar") })

    debugImplementation(libs.compose.ui.test.manifest)
    testImplementation(platform(libs.compose.bom))
    testImplementation(libs.compose.ui.test.junit4)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)

    ktlint(libs.ktlint)
}

val rustCode = files(
    repository.file("Cargo.toml"),
    repository.file("Cargo.lock"),
    repository.dir(".cargo"),
    listOf("denon-protocol", "denon-core", "denon-mobile").map { crate ->
        repository.dir("crates/$crate").asFileTree.matching { exclude("tests/**") }
    }
)

val buildRustLibrary = tasks.register<BuildRustLibrary>("buildRustLibrary") {
    rustSources.from(rustCode)
    workspace = repository
    abis = listOf(phoneAbi, emulatorAbi)
    minimumSdk = libs.versions.minSdk.map { it.toInt() }
    ndkVersion = libs.versions.ndk
    sdkDirectory = androidComponents.sdkComponents.sdkDirectory
}

val generateBindings = tasks.register<GenerateBindings>("generateBindings") {
    rustSources.from(rustCode)
    workspace = repository
    libraries = buildRustLibrary.flatMap { it.outputDirectory }
}

val collectRustLicences = tasks.register<CollectRustLicences>("collectRustLicences") {
    rustSources.from(rustCode, repository.file("about.toml"), repository.file("about.hbs"))
    workspace = repository
    targets = listOf("aarch64-linux-android", "x86_64-linux-android")
}

androidComponents.onVariants { variant ->
    variant.sources.jniLibs?.addGeneratedSourceDirectory(buildRustLibrary, BuildRustLibrary::outputDirectory)
    variant.sources.kotlin?.addGeneratedSourceDirectory(generateBindings, GenerateBindings::outputDirectory)
    variant.sources.assets?.addGeneratedSourceDirectory(collectRustLicences, CollectRustLicences::outputDirectory)
}

val checkCertificateComponent = tasks.register<CheckCertificateComponent>("checkCertificateComponent") {
    lockFile = repository.file("Cargo.lock")
    kotlinVersion = libs.versions.rustlsPlatformVerifier
}

tasks.named("preBuild") { dependsOn(checkCertificateComponent) }

fun JavaExec.runKtlint(vararg options: String) {
    group = "verification"
    classpath = ktlint
    mainClass = "com.pinterest.ktlint.Main"
    workingDir = rootDir
    args(*options, "**/src/**/*.kt", "**/*.kts", "!**/build/**")
}

tasks.register<JavaExec>("ktlintCheck") {
    description = "Checks the Kotlin code style."
    runKtlint()
}

tasks.register<JavaExec>("ktlintFormat") {
    description = "Corrects the Kotlin code style."
    runKtlint("--format")
}
