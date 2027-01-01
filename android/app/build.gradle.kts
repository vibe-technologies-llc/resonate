plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
    id("io.github.takahirom.roborazzi")
}

fun signingValue(property: String, environment: String): String? =
    providers.gradleProperty(property).orNull?.takeIf { it.isNotBlank() }
    ?: providers.environmentVariable(environment).orNull?.takeIf { it.isNotBlank() }

val releaseVersion: String =
    Regex("""^version = "([^"]+)"""", RegexOption.MULTILINE)
    .find(
        providers
            .fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml"))
            .asText
            .get()
    )!!.groupValues[1]

fun versionCodeOf(version: String): Int {
    val (core, preRelease) = version.substringBefore('+').split('-', limit = 2).let { it[0] to it.getOrNull(1) }
    val (major, minor, patch) = core.split('.').map { it.toInt() }
    val candidate = preRelease?.filter { it.isDigit() }?.toIntOrNull()?.coerceIn(0, 8) ?: 9
    return ((major * 100 + minor) * 100 + patch) * 10 + candidate
}

val testForksAtMost = 4

val shippedAbis = listOf("arm64-v8a", "x86_64")

fun abisListed(property: String): List<String> =
    providers
    .gradleProperty(property)
    .orNull
    ?.split(',')
    ?.map(String::trim)
    ?.filter(String::isNotEmpty)
    .orEmpty()

val debugAbis: List<String> =
    abisListed("android.injected.build.abi").firstOrNull { it in shippedAbis }?.let(::listOf)
    ?: abisListed("resonate.debugAbis").takeIf { it.isNotEmpty() }
    ?: shippedAbis

val releaseKeystore = signingValue("resonate.signing.storeFile", "RESONATE_SIGNING_STORE_FILE")

android {
    namespace = "org.resonate.android"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    ndkVersion = "30.0.16248370"
    defaultConfig {
        applicationId = "org.resonate.android"
        minSdk = 34
        targetSdk = 36
        versionCode = versionCodeOf(releaseVersion)
        versionName = releaseVersion
        testInstrumentationRunner = "org.resonate.android.WelcomedRunner"
    }
    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword =
                    requireNotNull(
                        signingValue(
                            "resonate.signing.storePassword",
                            "RESONATE_SIGNING_STORE_PASSWORD",
                        )
                    ) {
                        "Set resonate.signing.storePassword or RESONATE_SIGNING_STORE_PASSWORD"
                    }
                keyAlias =
                    requireNotNull(
                        signingValue("resonate.signing.keyAlias", "RESONATE_SIGNING_KEY_ALIAS")
                    ) {
                        "Set resonate.signing.keyAlias or RESONATE_SIGNING_KEY_ALIAS"
                    }
                keyPassword =
                    requireNotNull(
                        signingValue(
                            "resonate.signing.keyPassword",
                            "RESONATE_SIGNING_KEY_PASSWORD",
                        )
                    ) {
                        "Set resonate.signing.keyPassword or RESONATE_SIGNING_KEY_PASSWORD"
                    }
            }
        }
    }
    buildTypes {
        getByName("debug") {
            ndk { abiFilters += debugAbis }
        }
        getByName("release") {
            signingConfig = signingConfigs.findByName("release")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            ndk { abiFilters += listOf("arm64-v8a") }
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures { compose = true }
    androidResources { generateLocaleConfig = true }
    packaging { jniLibs.useLegacyPackaging = false }
    sourceSets { getByName("debug") { assets.directories.add("src/test/resources") } }
    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            all {
                it.maxHeapSize = "2g"
                it.maxParallelForks =
                    (Runtime.getRuntime().availableProcessors() / 2).coerceIn(1, testForksAtMost)
                it.inputs
                    .file(rootProject.layout.projectDirectory.file("../crates/resonate-ui/src/theme.rs"))
                    .withPropertyName("desktopPalette")
                    .withPathSensitivity(PathSensitivity.RELATIVE)
            }
        }
    }
}

roborazzi { outputDir.set(file("src/testDebug/screenshots")) }

kotlin {
    compilerOptions {
        optIn.addAll(
            "androidx.compose.material3.ExperimentalMaterial3Api",
            "androidx.compose.material3.ExperimentalMaterial3ExpressiveApi",
            "androidx.compose.foundation.ExperimentalFoundationApi",
        )
    }
}

abstract class RustBuild : DefaultTask() {
    @get:OutputDirectory abstract val kotlinDirectory: DirectoryProperty
    @get:OutputDirectory abstract val nativeDirectory: DirectoryProperty
    @get:Internal abstract val sdkDirectory: DirectoryProperty
    @get:Internal abstract val repository: DirectoryProperty
    @get:Input abstract val profile: Property<String>
    @get:Input abstract val lab: Property<Boolean>
    @get:Input abstract val abis: ListProperty<String>
    @get:Inject abstract val execution: ExecOperations

    @TaskAction
    fun build() {
        val requestedAbis = abis.get()
        execution.exec {
            workingDir(repository.get().asFile)
            val command =
                mutableListOf(
                    if (System.getProperty("os.name").startsWith("Windows")) "python"
                    else "python3",
                    repository.file("android/build-native.py").get().asFile.absolutePath,
                    "--sdk",
                    sdkDirectory.get().asFile.absolutePath,
                    "--profile",
                    profile.get(),
                    "--output",
                    kotlinDirectory.get().asFile.parentFile.absolutePath,
                )
            if (lab.get()) command.add("--lab")
            command.add("--abis")
            command.addAll(requestedAbis)
            commandLine(command)
        }
    }
}

androidComponents.onVariants { variant ->
    val release = variant.buildType == "release"
    val generated = layout.buildDirectory.dir(if (release) "generated/release" else "generated")
    val buildRust =
        tasks.register<RustBuild>("buildRust${variant.name.replaceFirstChar { it.uppercase() }}") {
            repository.set(rootProject.layout.projectDirectory.dir(".."))
            sdkDirectory.set(androidComponents.sdkComponents.sdkDirectory)
            profile.set(if (release) "release" else "debug")
            lab.set(!release)
            abis.set(if (release) listOf("arm64-v8a") else debugAbis)
            inputs.files(
                fileTree(repository.dir("crates")) {
                    include("**/*.rs", "**/Cargo.toml", "**/uniffi.toml")
                }
            )
            inputs.files(
                repository.file("Cargo.toml"),
                repository.file("Cargo.lock"),
                repository.file("android/build-native.py"),
            )
            kotlinDirectory.set(generated.map { it.dir("uniffi") })
            nativeDirectory.set(generated.map { it.dir("jniLibs") })
        }
    variant.sources.java?.addGeneratedSourceDirectory(buildRust) { it.kotlinDirectory }
    variant.sources.jniLibs?.addGeneratedSourceDirectory(buildRust) { it.nativeDirectory }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material3:material3-adaptive-navigation-suite")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.ui:ui-tooling-preview")
    debugImplementation("androidx.compose.ui:ui-tooling")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-navigation3:2.11.1")
    implementation("androidx.navigation3:navigation3-runtime:1.2.2")
    implementation("androidx.navigation3:navigation3-ui:1.2.2")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-core:1.13.0")
    implementation("com.materialkolor:material-kolor:5.0.1")
    implementation("com.google.zxing:core:3.5.4")
    implementation("androidx.core:core-ktx:1.20.0")
    implementation("androidx.media3:media3-session:1.11.1")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    testImplementation("junit:junit:4.13.2")
    testImplementation(platform("androidx.compose:compose-bom:2026.12.00"))
    testImplementation("androidx.compose.ui:ui-test-junit4")
    testImplementation("org.robolectric:robolectric:4.18.1")
    testImplementation("io.github.takahirom.roborazzi:roborazzi:1.82.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.7.0")
    androidTestImplementation("androidx.test.uiautomator:uiautomator:2.4.1")
    androidTestImplementation(platform("androidx.compose:compose-bom:2026.12.00"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.compose.ui:ui-test-junit4-accessibility")
}
