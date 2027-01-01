package io.github.varitras.denoncontrol.receiver

import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The network a receiver can be in. */
interface HomeNetwork {
    /** Changes with every other network the phone joins; `null` without Wi-Fi and cable. */
    val current: StateFlow<Long?>
}

/** Listens for as long as the app runs, so one per app is enough. */
class PhoneNetwork(private val connectivity: ConnectivityManager) : HomeNetwork {
    /** The last one joined comes last. */
    private val joined = LinkedHashSet<Network>()
    private val newest = MutableStateFlow(activeNetwork())

    override val current: StateFlow<Long?> = newest.asStateFlow()

    init {
        val request = HOME_TRANSPORTS.fold(NetworkRequest.Builder()) { builder, transport ->
            builder.addTransportType(transport)
        }
        connectivity.registerNetworkCallback(
            request.build(),
            object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    joined += network
                    publish()
                }

                override fun onLost(network: Network) {
                    joined -= network
                    publish()
                }
            }
        )
    }

    private fun publish() {
        newest.value = joined.lastOrNull()?.networkHandle
    }

    /** The answer until the first call back, which never comes when there is no such network. */
    private fun activeNetwork(): Long? {
        val network = connectivity.activeNetwork ?: return null
        val capabilities = connectivity.getNetworkCapabilities(network) ?: return null
        return network.networkHandle.takeIf { HOME_TRANSPORTS.any(capabilities::hasTransport) }
    }

    private companion object {
        val HOME_TRANSPORTS = listOf(NetworkCapabilities.TRANSPORT_WIFI, NetworkCapabilities.TRANSPORT_ETHERNET)
    }
}
