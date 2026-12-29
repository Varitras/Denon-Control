package io.github.varitras.denoncontrol.settings

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption.ATOMIC_MOVE
import java.nio.file.StandardCopyOption.REPLACE_EXISTING

private const val NEW_SUFFIX = ".new"

/** Into a new file that then takes the place of the old one, so that never half a file is left. */
@Throws(IOException::class)
internal fun File.replaceText(text: String) {
    val new = File(path + NEW_SUFFIX)
    // Android's own AtomicFile only logs when taking the place fails, and the user would not know.
    FileOutputStream(new).use { stream ->
        stream.write(text.encodeToByteArray())
        stream.fd.sync()
    }
    Files.move(new.toPath(), toPath(), ATOMIC_MOVE, REPLACE_EXISTING)
}
