package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.CurvesState
import io.github.varitras.denoncontrol.core.FfiConverterTypeReceiverView
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.settings.replaceText
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.util.Base64
import org.json.JSONObject

/** The last values of a receiver, and until when they were those of now, in milliseconds since 1970. */
data class KeptView(val view: ReceiverView, val at: Long)

/**
 * The last values of every receiver in `cache.json`, so that the app has something to show before
 * the receiver answers. They are written the way the receiver library hands them over, which only
 * the same [appVersion] is sure to read; what cannot be read is deleted. Not for the main thread.
 */
class ViewCache(directory: File, private val appVersion: Long) {
    private val file = File(directory, FILE)

    @Synchronized
    fun load(receiver: String): KeptView? = attempt {
        val views = views()
        if (views.has(receiver)) decode(views.getJSONObject(receiver)) else null
    }

    @Synchronized
    fun save(receiver: String, kept: KeptView) = change {
        it.put(receiver, JSONObject().put(AT, kept.at).put(VIEW, encode(kept.view.toKeep())))
    }

    /** What belongs to the receiver [name] goes to [newName], or nowhere. */
    @Synchronized
    fun move(name: String, newName: String?) = change { views ->
        val view = views.remove(name)
        if (newName != null) views.put(newName, view)
    }

    private fun change(change: (JSONObject) -> Unit) {
        val views = attempt(::views) ?: JSONObject()
        change(views)
        try {
            file.replaceText(JSONObject().put(VERSION, appVersion).put(VIEWS, views).toString())
        } catch (_: IOException) {
            // The next start then shows older values or none until the receiver answers.
        }
    }

    private fun views(): JSONObject {
        if (!file.exists()) return JSONObject()
        val saved = JSONObject(file.readText())
        return if (saved.getLong(VERSION) == appVersion) saved.getJSONObject(VIEWS) else JSONObject()
    }

    /** Damage shows itself as very different exceptions here, and all of them mean the same. */
    private fun <T> attempt(read: () -> T): T? = try {
        read()
    } catch (_: Exception) {
        file.delete()
        null
    }

    private fun encode(view: ReceiverView): String {
        val buffer = ByteBuffer.allocate(FfiConverterTypeReceiverView.allocationSize(view).toInt())
        FfiConverterTypeReceiverView.write(view, buffer)
        return Base64.getEncoder().encodeToString(buffer.array().copyOf(buffer.position()))
    }

    private fun decode(saved: JSONObject): KeptView {
        val view = ByteBuffer.wrap(Base64.getDecoder().decode(saved.getString(VIEW)))
        return KeptView(FfiConverterTypeReceiverView.read(view), saved.getLong(AT))
    }

    private companion object {
        const val FILE = "cache.json"
        const val VERSION = "version"
        const val VIEWS = "views"
        const val VIEW = "view"
        const val AT = "at"
    }
}

/** Without what is long or belongs to one sitting; nothing in it can be controlled. */
private fun ReceiverView.toKeep() = copy(
    connection = Connection.Disconnected,
    main = main.copy(takesCommands = false),
    zone2 = zone2?.copy(takesCommands = false),
    playing = playing?.copy(queue = emptyList()),
    equalizer = equalizer?.copy(state = CurvesState.NOT_READ, curves = emptyList()),
    history = emptyList()
)
