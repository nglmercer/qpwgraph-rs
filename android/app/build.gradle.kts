plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val desktop = rootProject.file("../apps/desktop")
val webAssets = layout.buildDirectory.dir("generated/remoteWeb")
val buildRemoteWeb by tasks.registering(Exec::class) {
    workingDir(desktop)
    inputs.dir(desktop.resolve("../../crates/pw-graph-i18n/locales"))
    inputs.files(fileTree(desktop) {
        include("src/**", "public/**", "*.ts", "index.html", "package.json", "bun.lock")
    })
    outputs.dir(webAssets)
    environment("VITE_GRAPH_TRANSPORT", "ws")
    commandLine("bun", "run", "vite", "build", "--outDir", webAssets.get().asFile, "--emptyOutDir")
}

tasks.named("preBuild").configure { dependsOn(buildRemoteWeb) }

android {
    sourceSets["main"].assets.srcDir(webAssets)
    namespace = "io.qpwgraph.relay"
    compileSdk = 35

    defaultConfig {
        applicationId = "io.qpwgraph.relay"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64", "armeabi-v7a")
        }
    }

    buildFeatures {
        compose = true
        prefab = true
    }

    packaging {
        jniLibs.useLegacyPackaging = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    lint {
        // The translated resource sets are intentionally partial; Android's
        // normal locale fallback supplies the English source string for keys
        // that have not been translated yet.
        disable += "MissingTranslation"
    }
}

dependencies {
    implementation("androidx.webkit:webkit:1.12.1")
    implementation(platform("androidx.compose:compose-bom:2024.12.01"))
    implementation("androidx.activity:activity-compose:1.10.0")
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-process:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("androidx.datastore:datastore-preferences:1.1.1")
    // QR scanning: CameraX preview + ML Kit barcode decoding.
    implementation("androidx.camera:camera-core:1.4.1")
    implementation("androidx.camera:camera-camera2:1.4.1")
    implementation("androidx.camera:camera-lifecycle:1.4.1")
    implementation("androidx.camera:camera-view:1.4.1")
    implementation("com.google.mlkit:barcode-scanning:17.3.0")
    testImplementation("junit:junit:4.13.2")
    // The `android.jar` used for JVM unit tests stubs every `org.json`
    // method to throw "not mocked", which would make the credential-store
    // tests fail before they exercise any real behaviour. A real
    // implementation on the unit-test classpath keeps those tests honest;
    // `unitTests.isReturnDefaultValues` would instead have them pass
    // vacuously against null results.
    testImplementation("org.json:json:20260814")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:core:1.6.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test:rules:1.6.1")
}

// Build the Rust bridge separately with cargo-ndk and copy the resulting
// libpw_graph_relay_android.so files into app/src/main/jniLibs/<abi>/.
