package io.github.varitras.denoncontrol.settings

import io.github.varitras.denoncontrol.tiles.RECENT_SOURCES
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption.REPLACE_EXISTING
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** Where the phone's volume keys set the receiver; elsewhere they are the phone's. [key] is the name in the settings. */
enum class VolumeKeys(val key: String) {
    /** Also while the phone is locked and in other apps, as long as the controls for it are there. */
    Always("always"),

    /** In the app and in its controls over the lock screen. */
    InApp("inApp"),
    Never("never")
}

/**
 * What the user set up in the app, in `settings.json`. Entries of a newer version of the app stay in
 * the file. One object per file; it is read at the first use. Reads and writes the disk, so not for
 * the main thread, but for any other one.
 */
class SettingsStore(directory: File) {
    private val file = File(directory, FILE)
    private var loaded: JSONObject? = null
    private var wasDamaged = false

    private val values: JSONObject get() = loaded ?: load().also { loaded = it }

    /** The name of the receiver shown last. */
    @get:Synchronized
    val receiver: String? get() = values.optString(RECEIVER).ifEmpty { null }

    @get:Synchronized
    val home: HomeSettings get() = homeSettingsOf(values.optionalObject(HOME) ?: JSONObject())

    /** Whether the receiver can be controlled from the lock screen. */
    @get:Synchronized
    val isOnLockScreen: Boolean get() = values.optBoolean(LOCK_SCREEN)

    /** Whose the phone's volume keys are. */
    @get:Synchronized
    val volumeKeys: VolumeKeys
        get() = VolumeKeys.entries.find { it.key == values.optString(VOLUME_KEYS) } ?: VolumeKeys.Always

    /** Whether the file could not be used and the app starts without; `true` only once. */
    @Synchronized
    fun takeDamage(): Boolean {
        values
        return wasDamaged.also { wasDamaged = false }
    }

    /** The tokens of the sources used last at this receiver, the newest first. */
    @Synchronized
    fun recentSources(receiver: String): List<String> {
        val tokens = values.optionalObject(RECENT_SOURCES_OF)?.optionalArray(receiver) ?: return emptyList()
        return List(tokens.length(), tokens::getString).take(RECENT_SOURCES)
    }

    @Synchronized
    @Throws(IOException::class)
    fun saveReceiver(name: String?) {
        values.put(RECEIVER, name)
        save()
    }

    @Synchronized
    @Throws(IOException::class)
    fun saveOnLockScreen(isWanted: Boolean) {
        values.put(LOCK_SCREEN, isWanted)
        save()
    }

    @Synchronized
    @Throws(IOException::class)
    fun saveVolumeKeys(keys: VolumeKeys) {
        values.put(VOLUME_KEYS, keys.key)
        save()
    }

    @Synchronized
    @Throws(IOException::class)
    fun saveHome(home: HomeSettings) {
        val saved = values.optionalObject(HOME) ?: JSONObject()
        home.writeTo(saved)
        values.put(HOME, saved)
        save()
    }

    @Synchronized
    @Throws(IOException::class)
    fun saveRecentSources(receiver: String, tokens: List<String>) {
        val saved = values.optionalObject(RECENT_SOURCES_OF) ?: JSONObject()
        values.put(RECENT_SOURCES_OF, saved.put(receiver, JSONArray(tokens)))
        save()
    }

    /** What belongs to the receiver [name] goes to [newName], or nowhere. */
    @Synchronized
    @Throws(IOException::class)
    fun moveReceiver(name: String, newName: String?) {
        val saved = values.optionalObject(RECENT_SOURCES_OF) ?: return
        val tokens = saved.remove(name) ?: return
        if (newName != null) saved.put(newName, tokens)
        save()
    }

    private fun load(): JSONObject {
        if (!file.exists()) return JSONObject()
        return try {
            JSONObject(file.readText()).also(::check)
        } catch (_: JSONException) {
            startAnew()
        } catch (_: IOException) {
            startAnew()
        }
    }

    private fun startAnew(): JSONObject {
        wasDamaged = true
        try {
            Files.move(file.toPath(), File(file.path + DAMAGED_SUFFIX).toPath(), REPLACE_EXISTING)
        } catch (_: IOException) {
            // Then the next save takes its place; the user hears that the settings are new either way.
        }
        return JSONObject()
    }

    /** Finds damage now, not in the middle of a change. */
    @Throws(JSONException::class)
    private fun check(saved: JSONObject) {
        saved.optionalObject(HOME)?.let(::homeSettingsOf)
        val sources = saved.optionalObject(RECENT_SOURCES_OF) ?: return
        sources.keys().forEach { sources.getJSONArray(it) }
    }

    private fun save() {
        values.put(FORMAT, maxOf(values.optInt(FORMAT), CURRENT_FORMAT))
        file.replaceText(values.toString())
    }

    private companion object {
        const val FILE = "settings.json"
        const val DAMAGED_SUFFIX = ".damaged"
        const val FORMAT = "format"
        const val CURRENT_FORMAT = 1
        const val RECEIVER = "receiver"
        const val HOME = "home"
        const val LOCK_SCREEN = "lockScreen"
        const val VOLUME_KEYS = "volumeKeys"
        const val RECENT_SOURCES_OF = "recentSources"
    }
}
