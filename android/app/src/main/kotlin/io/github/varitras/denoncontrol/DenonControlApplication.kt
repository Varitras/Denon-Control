package io.github.varitras.denoncontrol

import android.app.Application
import android.net.ConnectivityManager
import androidx.lifecycle.SavedStateHandle
import io.github.varitras.denoncontrol.core.CoverException
import io.github.varitras.denoncontrol.core.isSoundOnly
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.music.Pictures
import io.github.varitras.denoncontrol.receiver.ConnectionModel
import io.github.varitras.denoncontrol.receiver.LibraryReceiverLink
import io.github.varitras.denoncontrol.receiver.PhoneNetwork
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
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val link by lazy { LibraryReceiverLink.open(this) }
    private val network by lazy { PhoneNetwork(getSystemService(ConnectivityManager::class.java)) }

    private val settings by lazy { SettingsStore(filesDir) }
    private val covers by lazy { Covers(load = ::loadCover) }
    private val pictures by lazy { Pictures(load = ::loadCover) }
    private val cache by lazy {
        ViewCache(filesDir, appVersion = packageManager.getPackageInfo(packageName, 0).longVersionCode)
    }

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

    fun connectionModel() = ConnectionModel(link, settings, cache, network, afterwards = scope)

    fun homeModel(connection: ConnectionModel) = HomeModel(
        connection.state,
        settings,
        covers,
        ::isSoundOnly,
        connection::tell,
        afterwards = scope
    )

    fun musicModel(connection: ConnectionModel, saved: SavedStateHandle) =
        MusicModel(link, connection.state, pictures, connection::tell, saved)
}
