package io.github.varitras.denoncontrol

import android.app.Application
import android.graphics.Bitmap
import android.net.ConnectivityManager
import androidx.lifecycle.SavedStateHandle
import io.github.varitras.denoncontrol.background.ReceiverService
import io.github.varitras.denoncontrol.background.controlsStarts
import io.github.varitras.denoncontrol.core.CoverException
import io.github.varitras.denoncontrol.core.isSoundOnly
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.music.Pictures
import io.github.varitras.denoncontrol.receiver.LibraryReceiverLink
import io.github.varitras.denoncontrol.receiver.PhoneNetwork
import io.github.varitras.denoncontrol.receiver.ReceiverConnection
import io.github.varitras.denoncontrol.receiver.ViewCache
import io.github.varitras.denoncontrol.settings.SettingsStore
import io.github.varitras.denoncontrol.tiles.Covers
import io.github.varitras.denoncontrol.tiles.HomeModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/** Holds what exists once per app. */
class DenonControlApplication : Application() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val link by lazy { LibraryReceiverLink.open(this) }
    private val network by lazy { PhoneNetwork(getSystemService(ConnectivityManager::class.java)) }

    private val settings by lazy { SettingsStore(filesDir) }
    private val covers by lazy { Covers(load = ::loadCover) }
    private val pictures by lazy { Pictures(load = ::loadCover) }
    private val cache by lazy {
        ViewCache(filesDir, appVersion = packageManager.getPackageInfo(packageName, 0).longVersionCode)
    }

    val connection by lazy { ReceiverConnection(link, settings, cache, network, scope).also(::showOutside) }

    private fun showOutside(connection: ReceiverConnection) {
        scope.launch {
            controlsStarts(connection.state).collect {
                ReceiverService.start(
                    this@DenonControlApplication,
                    ReceiverService.showIntent(this@DenonControlApplication)
                )
            }
        }
    }

    /** The picture of what plays, `null` when it did not arrive. */
    suspend fun cover(url: String): Bitmap? = covers.get(url)?.picture

    /** The library is loaded while Android still prepares the screen, which waits for less of it then. */
    override fun onCreate() {
        super.onCreate()
        scope.launch(Dispatchers.Default) { link }
    }

    /** Without its picture a tile shows the source and a list the first letter; why there is none would help nobody. */
    private suspend fun loadCover(url: String): ByteArray? = try {
        link.cover(url)
    } catch (_: CoverException) {
        null
    }

    fun homeModel() = HomeModel(
        connection.state,
        settings,
        covers,
        ::isSoundOnly,
        connection::tell,
        afterwards = scope
    )

    fun musicModel(saved: SavedStateHandle) = MusicModel(link, connection.state, pictures, connection::tell, saved)
}
