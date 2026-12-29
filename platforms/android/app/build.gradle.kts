import java.io.ByteArrayOutputStream

plugins {
    id("com.android.application")
}

/** The names of a processor: for Android, for Rust. */
val processors = mapOf("arm64-v8a" to "aarch64-linux-android", "x86_64" to "x86_64-linux-android")

/** All of them, or the ones of -Pabi=x86_64, which is faster for a test on one device. */
val abis = (findProperty("abi") as String?)?.split(",") ?: processors.keys.toList()

android {
    namespace = "io.github.ghoshsrinjoy.sensation"
    compileSdk = 36
    ndkVersion = "29.0.14206865"
    defaultConfig {
        applicationId = "io.github.ghoshsrinjoy.sensation"
        minSdk = 26
        targetSdk = 36
        versionCode = 2
        versionName = "2.2.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += abis }
    }
}

/** Builds the engine with cargo, one library for every processor. */
abstract class Engine : DefaultTask() {
    @get:Input abstract val targets: MapProperty<String, String>
    @get:Input abstract val ndk: Property<String>
    @get:Input abstract val lowest: Property<Int>
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:Internal abstract val crate: DirectoryProperty
    @get:Internal abstract val work: DirectoryProperty
    @get:OutputDirectory abstract val libraries: DirectoryProperty
    @get:Inject abstract val run: ExecOperations

    @TaskAction
    fun build() {
        val system = System.getProperty("os.name").lowercase()
        val host = if ("windows" in system) "windows-x86_64" else if ("mac" in system) "darwin-x86_64" else "linux-x86_64"
        val tools = File(ndk.get(), "toolchains/llvm/prebuilt/$host/bin")
        val end = if ("windows" in system) ".exe" else ""
        // The compiler writes the places of its sources into the library. Nobody who has the app needs to know in which folders,
        // and so under which name, somebody has built it.
        val rust = ByteArrayOutputStream().also { run.exec { workingDir = crate.get().asFile; commandLine("rustc", "--print", "sysroot"); standardOutput = it } }.toString().trim()
        val cargo = System.getenv("CARGO_HOME") ?: File(System.getProperty("user.home"), ".cargo").path
        val folders = mapOf(rust to "rust", cargo to "cargo", crate.get().asFile.parentFile.parentFile.parentFile.path to "sensation")
        for ((abi, target) in targets.get()) {
            val low = target.replace('-', '_')
            run.exec {
                workingDir = crate.get().asFile
                environment("CARGO_TARGET_DIR", work.get().asFile.path)
                environment("CARGO_TARGET_${low.uppercase()}_LINKER", File(tools, "clang$end").path)
                val flags = listOf("-Clink-arg=--target=$target${lowest.get()}") + folders.map { (from, to) -> "--remap-path-prefix=$from=$to" }
                environment("CARGO_ENCODED_RUSTFLAGS", flags.joinToString("\u001f")) // a folder may have a space in its name
                environment("CC_$low", File(tools, "clang$end").path)
                environment("CFLAGS_$low", "--target=$target${lowest.get()}")
                environment("AR_$low", File(tools, "llvm-ar$end").path)
                commandLine("cargo", "build", "--release", "--locked", "--target", target)
            }
            val library = work.file("$target/release/libsensation.so").get().asFile
            library.copyTo(libraries.file("$abi/libsensation.so").get().asFile, overwrite = true)
        }
    }
}

val repo = rootDir.parentFile.parentFile
val engine = tasks.register<Engine>("engine") {
    targets = processors.filterKeys { it in abis }
    ndk = androidComponents.sdkComponents.ndkDirectory.map { it.asFile.path }
    lowest = 26
    crate = File(rootDir, "native")
    work = layout.buildDirectory.dir("cargo")
    sources.from(fileTree(File(rootDir, "native")) { exclude("target/**") }, fileTree(File(repo, "engine")) { exclude("target/**") })
}

/**
 * What the app shares with the Python package: the list of models, how to calculate distances, and the picture for the trial.
 * And a page with the licenses of everything that is in the app. A screen reader can jump from one heading to the next.
 */
abstract class Shared : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.NAME_ONLY) abstract val files: ConfigurableFileCollection
    @get:InputFiles @get:PathSensitive(PathSensitivity.NAME_ONLY) abstract val licenses: ConfigurableFileCollection
    @get:OutputDirectory abstract val assets: DirectoryProperty

    @TaskAction
    fun copy() {
        files.forEach { it.copyTo(assets.file(it.name).get().asFile, overwrite = true) }
        val text = licenses.joinToString("\n") { it.readText() }.replace("&", "&amp;").replace("<", "&lt;")
        val style = "body{background:#10131a;color:#f6f7fa;font:1.1rem sans-serif;margin:1.2rem}pre{font:inherit;white-space:pre-wrap;overflow-wrap:anywhere}"
        val body = text.split(Regex("(?m)^=== ")).filter(String::isNotBlank).joinToString("") { "<h2>${it.substringBefore(" ===\n")}</h2><pre>${it.substringAfter('\n').trim()}</pre>" }
        val head = "<meta charset=utf-8><meta name=viewport content='width=device-width'><title>Licenses</title><style>$style</style>"
        assets.file("licenses.html").get().asFile.writeText("<!doctype html><html lang=en>$head$body</html>")
    }
}

val shared = tasks.register<Shared>("shared") {
    files.from(listOf("models.json", "distance.onnx", "crossing.bin").map { File(repo, "python/sensation/$it") })
    licenses.from(File(repo, "engine/licenses.txt"), file("onnxruntime.txt"))
}

/** Takes only the library out of the package of the runtime. Its classes for Java send its makers how it is used. */
abstract class Runtime : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.NAME_ONLY) abstract val packages: ConfigurableFileCollection
    @get:OutputDirectory abstract val libraries: DirectoryProperty
    @get:Inject abstract val files: FileSystemOperations
    @get:Inject abstract val archives: ArchiveOperations

    @TaskAction
    fun take() = files.sync {
        from(packages.map(archives::zipTree)) { include("jni/*/libonnxruntime.so") }
        eachFile { path = path.removePrefix("jni/") }
        includeEmptyDirs = false
        into(libraries)
    }
}

val models = configurations.create("models") { isCanBeConsumed = false }
val runtime = tasks.register<Runtime>("runtime") { packages.from(models) }

androidComponents.onVariants {
    it.sources.jniLibs?.addGeneratedSourceDirectory(engine, Engine::libraries)
    it.sources.jniLibs?.addGeneratedSourceDirectory(runtime, Runtime::libraries)
    it.sources.assets?.addGeneratedSourceDirectory(shared, Shared::assets)
}

dependencies {
    models("com.microsoft.onnxruntime:onnxruntime-android:1.32.0@aar")
    implementation("androidx.camera:camera-camera2:1.7.0")
    implementation("androidx.camera:camera-lifecycle:1.7.0")
    implementation("androidx.lifecycle:lifecycle-service:2.11.1")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
}
