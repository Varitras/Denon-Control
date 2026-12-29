package io.github.varitras.denoncontrol.settings

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption.ATOMIC_MOVE
import java.nio.file.StandardCopyOption.REPLACE_EXISTING
import org.json.JSONException
import org.json.JSONObject

/**
 * What the user set up in the app, in `settings.json`. Entries of a newer version of the app stay in
 * the file. Reads and writes the disk, so not for the main thread.
 */
class SettingsStore(directory: File) {
    private val file = File(directory, FILE)
    private var values = JSONObject()

    /** The name of the receiver shown last. */
    val receiver: String? get() = values.optString(RECEIVER).ifEmpty { null }

    /** Whether the file could be used; a damaged one is put aside and the app starts without. */
    fun load(): Boolean {
        values = JSONObject()
        if (!file.exists()) return true
        return try {
            values = JSONObject(file.readText())
            true
        } catch (_: JSONException) {
            file.renameTo(File(file.path + DAMAGED_SUFFIX))
            false
        } catch (_: IOException) {
            false
        }
    }

    @Throws(IOException::class)
    fun saveReceiver(name: String?) {
        values.put(RECEIVER, name)
        save()
    }

    /** Into a new file that then takes the place of the old one, so that never half a file is left. */
    private fun save() {
        values.put(FORMAT, maxOf(values.optInt(FORMAT), CURRENT_FORMAT))
        val new = File(file.path + NEW_SUFFIX)
        // Android's own AtomicFile only logs when taking the place fails, and the user would not know.
        FileOutputStream(new).use { stream ->
            stream.write(values.toString().encodeToByteArray())
            stream.fd.sync()
        }
        Files.move(new.toPath(), file.toPath(), ATOMIC_MOVE, REPLACE_EXISTING)
    }

    private companion object {
        const val FILE = "settings.json"
        const val DAMAGED_SUFFIX = ".damaged"
        const val NEW_SUFFIX = ".new"
        const val FORMAT = "format"
        const val CURRENT_FORMAT = 1
        const val RECEIVER = "receiver"
    }
}
