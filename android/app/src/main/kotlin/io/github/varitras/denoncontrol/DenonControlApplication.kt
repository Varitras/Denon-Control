package io.github.varitras.denoncontrol

import android.app.Application
import android.net.ConnectivityManager
import io.github.varitras.denoncontrol.receiver.ConnectionModel
import io.github.varitras.denoncontrol.receiver.LibraryReceiverLink
import io.github.varitras.denoncontrol.receiver.PhoneNetwork
import io.github.varitras.denoncontrol.receiver.ViewCache
import io.github.varitras.denoncontrol.settings.SettingsStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/** Holds what exists once per app. */
class DenonControlApplication : Application() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val link by lazy { LibraryReceiverLink.open(this) }
    private val network by lazy { PhoneNetwork(getSystemService(ConnectivityManager::class.java)) }

    private val settings by lazy { SettingsStore(filesDir) }
    private val cache by lazy {
        ViewCache(filesDir, appVersion = packageManager.getPackageInfo(packageName, 0).longVersionCode)
    }

    fun connectionModel() = ConnectionModel(link, settings, cache, network, afterwards = scope)
}
