import javax.inject.Inject
import org.gradle.api.DefaultTask
import org.gradle.api.file.ConfigurableFileCollection
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.file.FileSystemOperations
import org.gradle.api.file.RegularFileProperty
import org.gradle.api.provider.ListProperty
import org.gradle.api.provider.Property
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.InputDirectory
import org.gradle.api.tasks.InputFiles
import org.gradle.api.tasks.Internal
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import org.gradle.process.ExecOperations

/** A task that runs cargo in the Rust workspace beside `android/`. */
abstract class CargoTask : DefaultTask() {
    /** Everything the result depends on. */
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val rustSources: ConfigurableFileCollection

    @get:Internal
    abstract val workspace: DirectoryProperty

    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty

    @get:Inject
    protected abstract val processes: ExecOperations

    @get:Inject
    protected abstract val files: FileSystemOperations

    protected fun emptyOutput() {
        files.delete { delete(outputDirectory.asFileTree) }
    }

    protected fun cargo(arguments: List<String>, environment: Map<String, String> = emptyMap()) {
        processes.exec {
            workingDir(workspace)
            environment(environment)
            commandLine(listOf("cargo") + arguments)
        }
    }

    protected companion object {
        const val PACKAGE = "denon-mobile"
        const val LIBRARY = "libdenon_mobile.so"
    }
}

/** Builds the receiver library once per ABI, into the folders the app package expects. */
abstract class BuildRustLibrary : CargoTask() {
    @get:Input
    abstract val abis: ListProperty<String>

    @get:Input
    abstract val minimumSdk: Property<Int>

    @get:Input
    abstract val ndkVersion: Property<String>

    @get:Internal
    abstract val sdkDirectory: DirectoryProperty

    @TaskAction
    fun build() {
        val ndk = sdkDirectory.dir("ndk/${ndkVersion.get()}").get().asFile
        check(ndk.isDirectory) { "The Android NDK ${ndkVersion.get()} is missing: $ndk" }
        emptyOutput()
        val targets = abis.get().flatMap { listOf("--target", it) }
        val output = outputDirectory.get().asFile.path
        val platform = listOf("--platform", minimumSdk.get().toString(), "--output-dir", output)
        val build = listOf("build", "--release", "--locked", "--package", PACKAGE, "--lib")
        cargo(listOf("ndk") + targets + platform + build, mapOf("ANDROID_NDK_HOME" to ndk.path))
    }
}

/** Writes the Kotlin side of the receiver library, read from the built library itself. */
abstract class GenerateBindings : CargoTask() {
    /** The output of [BuildRustLibrary]; every ABI has the same interface. */
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val libraries: DirectoryProperty

    @TaskAction
    fun generate() {
        emptyOutput()
        val library = libraries.asFileTree.matching { include("*/$LIBRARY") }.files.min()
        val run = listOf("run", "--quiet", "--locked", "--package", PACKAGE)
        val program = listOf("--features", "bindgen", "--bin", "uniffi-bindgen", "--", "generate")
        val output = listOf("--language", "kotlin", "--no-format", "--out-dir", outputDirectory.get().asFile.path)
        cargo(run + program + output + library.path)
    }
}

/** Lists the licences of the Rust parts; one that is not accepted in `about.toml` ends the build. */
abstract class CollectRustLicences : CargoTask() {
    @get:Input
    abstract val targets: ListProperty<String>

    @TaskAction
    fun collect() {
        emptyOutput()
        val manifest = listOf("--manifest-path", "crates/$PACKAGE/Cargo.toml")
        val list = outputDirectory.file(FILE).get().asFile.path
        val triples = targets.get().flatMap { listOf("--target", it) }
        cargo(listOf("about", "generate", "--fail", "--locked") + manifest + triples + listOf("about.hbs", "-o", list))
    }

    private companion object {
        /** In the assets of the app. */
        const val FILE = "rust-licences.txt"
    }
}

/**
 * The certificate check has a Rust and a Kotlin half that only work in the same version, and each is
 * updated by another tool.
 */
abstract class CheckCertificateComponent : DefaultTask() {
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val lockFile: RegularFileProperty

    @get:Input
    abstract val kotlinVersion: Property<String>

    @TaskAction
    fun check() {
        val entry = Regex("""name = "$CRATE"\s+version = "([^"]+)"""")
        val rustVersion = entry.find(lockFile.get().asFile.readText())?.groupValues?.get(1)
        check(rustVersion == kotlinVersion.get()) {
            "$CRATE is $rustVersion in Cargo.lock, but rustlsPlatformVerifier is ${kotlinVersion.get()} in libs.versions.toml"
        }
    }

    private companion object {
        const val CRATE = "rustls-platform-verifier-android"
    }
}
