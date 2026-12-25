import java.io.File
import java.io.FileInputStream
import java.util.Properties

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

fun nonBlank(vararg values: String?): String? =
    values.firstNotNullOfOrNull { it?.trim()?.takeIf(String::isNotEmpty) }

val keystoreProps = Properties()
val keystorePropsFile = rootProject.file("key.properties")
if (keystorePropsFile.exists()) {
    FileInputStream(keystorePropsFile).use { keystoreProps.load(it) }
}

val envStorePath = nonBlank(System.getenv("DAY0_KEYSTORE_PATH"))
val propStorePath = nonBlank(keystoreProps.getProperty("storeFile"))
val releaseStoreFile: File? = when {
    envStorePath != null -> rootProject.file(envStorePath)
    propStorePath != null -> {
        val fromRoot = rootProject.file(propStorePath)
        if (fromRoot.exists()) fromRoot else file(propStorePath)
    }
    else -> null
}
val releaseStorePassword = nonBlank(
    System.getenv("DAY0_KEYSTORE_PASSWORD"),
    keystoreProps.getProperty("storePassword"),
)
val releaseKeyAlias = nonBlank(
    System.getenv("DAY0_KEY_ALIAS"),
    keystoreProps.getProperty("keyAlias"),
)
val releaseKeyPassword = nonBlank(
    System.getenv("DAY0_KEY_PASSWORD"),
    keystoreProps.getProperty("keyPassword"),
)
val hasReleaseSigning = releaseStoreFile != null
    && releaseStoreFile.isFile
    && releaseStorePassword != null
    && releaseKeyAlias != null
    && releaseKeyPassword != null
val anySigningConfigured = releaseStoreFile != null
    || releaseStorePassword != null
    || releaseKeyAlias != null
    || releaseKeyPassword != null

gradle.taskGraph.whenReady {
    val buildingRelease = allTasks.any { it.name.contains("Release", ignoreCase = true) }
    if (buildingRelease && !hasReleaseSigning) {
        val detail = if (releaseStoreFile != null && !releaseStoreFile.isFile) {
            "Keystore file not found at: ${releaseStoreFile.absolutePath}"
        } else {
            "Release keystore credentials are incomplete."
        }
        val requireRelease = System.getenv("DAY0_REQUIRE_RELEASE_SIGNING")
            ?.let { it.equals("true", ignoreCase = true) || it == "1" } == true
        if (requireRelease || anySigningConfigured) {
            throw GradleException("Release signing failed: $detail")
        }
    }
    val packagingBinary = allTasks.any {
        it.name.startsWith("assemble", ignoreCase = true) ||
            it.name.startsWith("bundle", ignoreCase = true)
    }
    if (packagingBinary) {
        val requiredAbis = project.extra["day0ActiveAbis"] as? List<*> ?: emptyList<String>()
        val missingSo = requiredAbis
            .map { it.toString() }
            .filter { abi -> !file("src/main/jniLibs/$abi/libday0_ffi.so").isFile }
        if (missingSo.isNotEmpty()) {
            throw GradleException(
                "Missing libday0_ffi.so for ABI(s): ${missingSo.joinToString(", ")}. " +
                    "Run .\\build_android_rust.ps1 -Release (or pass --target-platform android-arm64) before packaging.",
            )
        }
    }
}

android {
    namespace = "dev.day0.day0_mobile"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = "28.2.13676358"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "dev.day0.day0_mobile"
        minSdk = maxOf(24, flutter.minSdkVersion)
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    // Only ship ABIs that have matching libday0_ffi.so binaries; stay compatible with default `flutter build apk`,
    // explicit `--target-platform`, and `--split-per-abi`.
    val supportedAbis = listOf("arm64-v8a", "x86_64")
    val platformToAbi = mapOf(
        "android-arm64" to "arm64-v8a",
        "android-x64" to "x86_64",
    )
    val requestedPlatforms = project.findProperty("target-platform")?.toString()
        ?.split(",")?.map { it.trim() }?.filter { it.isNotEmpty() }
    val requestedSupportedAbis = requestedPlatforms
        ?.mapNotNull { platformToAbi[it] }
        ?.distinct()
    if (splits.abi.isEnable) {
        if (requestedPlatforms == null || "android-arm" in requestedPlatforms) {
            throw GradleException(
                "armeabi-v7a is not supported (no libday0_ffi.so). " +
                    "Pass --target-platform android-arm64,android-x64 when using --split-per-abi.",
            )
        }
        project.extra["day0ActiveAbis"] = requestedSupportedAbis?.ifEmpty { supportedAbis } ?: supportedAbis
    } else {
        if (requestedPlatforms != null && "android-arm" in requestedPlatforms && requestedSupportedAbis.isNullOrEmpty()) {
            throw GradleException(
                "armeabi-v7a is not supported (no libday0_ffi.so). " +
                    "Use --target-platform android-arm64 or android-x64.",
            )
        }
        // Plain `flutter build apk` passes `-Ptarget-platform=android-arm,android-arm64,android-x64`;
        // strip unsupported `android-arm` cleanly while keeping only supported ABIs.
        val activeAbis = requestedSupportedAbis?.takeIf { it.isNotEmpty() } ?: supportedAbis
        project.extra["day0ActiveAbis"] = activeAbis
        defaultConfig.ndk {
            abiFilters.clear()
            abiFilters.addAll(activeAbis)
        }
    }

    signingConfigs {
        if (hasReleaseSigning) {
            create("release") {
                storeFile = releaseStoreFile
                storePassword = releaseStorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }

    buildTypes {
        release {
            // FlutterPlugin automatically configures R8/minify/shrink + proguard-rules.pro unless -Pshrink=false.
            signingConfig = if (hasReleaseSigning) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}
