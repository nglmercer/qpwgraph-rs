plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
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
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }
}

dependencies {
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("com.google.zxing:core:3.5.3")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20260814")
    implementation("androidx.webkit:webkit:1.12.1")
    implementation("androidx.activity:activity:1.10.0")
    implementation("androidx.core:core-ktx:1.15.0")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:core:1.6.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
}
