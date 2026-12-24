package app.pluto.mobile

// The phone's default network, told to the core (`retries.rs`): a server out
// of reach is tried at once when there is a network or when it changed, and
// never without one. Android only tells while the screen or the service
// needs the connection. Everything here runs on the main thread.

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper

// Who needs the connection.
enum class Need { Screen, Service }

// The default network as its callback tells it. Its handle is not enough:
// with a VPN on, the default network is the VPN, which stays the same one
// while Wi-Fi and the mobile network replace each other beneath it. What
// comes anew counts as a change: a transport, an address, Internet that
// answers. What goes does not: there is nothing to try on it, and a session
// that it breaks is found by its silence.
class DefaultNetwork {
    private var handle: Long? = null
    private var blocked = false
    private var suspended = false
    private var changes = 0L

    // As last told; none before Android's first word on a new network.
    private var transports: Set<Int>? = null
    private var validated = true
    private var addresses: Set<String>? = null

    // The network Pluto may use now, as a number that changes with it; none
    // without a network, while Android blocks it (an app whose battery use
    // it restricts, a phone asleep) or while it carries nothing (the mobile
    // network in a tunnel).
    val usable: Long? get() = changes.takeIf { handle != null && !blocked && !suspended }

    fun available(network: Long) {
        if (network == handle) return
        handle = network
        changes++
        // What the new one is comes in calls of their own, right after.
        blocked = false
        suspended = false
        transports = null
        validated = true
        addresses = null
    }

    fun blocked(network: Long, on: Boolean) {
        if (network == handle) blocked = on
    }

    fun capabilities(network: Long, transports: Set<Int>, validated: Boolean, suspended: Boolean) {
        if (network != handle) return
        if (gained(this.transports, transports) || validated && !this.validated) changes++
        this.transports = transports
        this.validated = validated
        this.suspended = suspended
    }

    fun addresses(network: Long, addresses: Set<String>) {
        if (network != handle) return
        if (gained(this.addresses, addresses)) changes++
        this.addresses = addresses
    }

    // Another network that takes over comes first: losing the one it
    // replaced is no news.
    fun lost(network: Long) {
        if (network == handle) handle = null
    }

    private fun <T> gained(before: Set<T>?, now: Set<T>) = before != null && !before.containsAll(now)
}

interface NetworkSource {
    // Tells the network there is, at once, then again until `stop`, whether
    // it changed or not.
    fun start(tell: (Long?) -> Unit)
    fun stop()
}

// Tells the network's changes, and nothing else: Android calls back for each
// move of the signal, and a word to the core draws the screen again.
class NetworkWatch(private val source: NetworkSource, private val changed: (Long?) -> Unit) {
    private val needs = mutableSetOf<Need>()
    private var network: Long? = null

    fun need(who: Need, on: Boolean) {
        val watched = needs.isNotEmpty()
        if (on) needs += who else needs -= who
        if (needs.isNotEmpty() == watched) return
        if (watched) {
            source.stop()
            tell(null)
        } else {
            // A change on its way when the watch stopped stays out.
            source.start { if (needs.isNotEmpty()) tell(it) }
        }
    }

    private fun tell(now: Long?) {
        if (now == network) return
        network = now
        changed(now)
    }
}

class SystemNetwork(context: Context) : NetworkSource {
    private val manager = context.getSystemService(ConnectivityManager::class.java)
    private var callback: ConnectivityManager.NetworkCallback? = null

    override fun start(tell: (Long?) -> Unit) {
        val state = DefaultNetwork()
        // The callback says nothing while there is no network.
        manager.activeNetwork?.let { state.available(it.networkHandle) }
        tell(state.usable)
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                state.available(network.networkHandle)
                tell(state.usable)
            }

            override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
                state.capabilities(
                    network.networkHandle,
                    TRANSPORTS.filterTo(mutableSetOf(), capabilities::hasTransport),
                    validated = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED),
                    suspended = !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_SUSPENDED),
                )
                tell(state.usable)
            }

            override fun onLinkPropertiesChanged(network: Network, properties: LinkProperties) {
                // Without their flags, which change as an address ages.
                val addresses = properties.linkAddresses.mapNotNullTo(mutableSetOf()) { it.address.hostAddress }
                state.addresses(network.networkHandle, addresses)
                tell(state.usable)
            }

            override fun onBlockedStatusChanged(network: Network, blocked: Boolean) {
                state.blocked(network.networkHandle, blocked)
                tell(state.usable)
            }

            override fun onLost(network: Network) {
                state.lost(network.networkHandle)
                tell(state.usable)
            }
        }
        // Android limits how many callbacks an app holds: refused one, Pluto
        // goes on as if there always were a network.
        runCatching { manager.registerDefaultNetworkCallback(callback, Handler(Looper.getMainLooper())) }
            .onSuccess { this.callback = callback }
            .onFailure { tell(UNKNOWN) }
    }

    override fun stop() {
        callback?.let(manager::unregisterNetworkCallback)
        callback = null
    }

    private companion object {
        const val UNKNOWN = 0L

        // What carries a VPN; one that comes or goes is a network of its own.
        val TRANSPORTS = listOf(
            NetworkCapabilities.TRANSPORT_WIFI,
            NetworkCapabilities.TRANSPORT_CELLULAR,
            NetworkCapabilities.TRANSPORT_ETHERNET,
            NetworkCapabilities.TRANSPORT_BLUETOOTH,
        )
    }
}
