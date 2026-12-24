package app.pluto.mobile

import android.net.NetworkCapabilities.TRANSPORT_CELLULAR
import android.net.NetworkCapabilities.TRANSPORT_VPN
import android.net.NetworkCapabilities.TRANSPORT_WIFI
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val WIFI = 100L
private const val MOBILE = 101L
private const val VPN = 102L

class NetworkWatchTest {
    // Android's side: the callbacks registered, and what they would tell.
    private class Phone(var network: Long?) : NetworkSource {
        var registered = 0
        var tell: (Long?) -> Unit = {}

        override fun start(tell: (Long?) -> Unit) {
            registered++
            this.tell = tell
            tell(network)
        }

        override fun stop() {
            registered--
        }
    }

    @Test
    fun registeredOnlyWhileSomethingNeedsIt() {
        val phone = Phone(WIFI)
        val told = mutableListOf<Long?>()
        val watch = NetworkWatch(phone, told::add)
        // Nothing needed it yet.
        watch.need(Need.Screen, false)
        assertEquals(0, phone.registered)
        watch.need(Need.Screen, true)
        watch.need(Need.Service, true)
        watch.need(Need.Service, true)
        assertEquals(1, phone.registered)
        // The screen goes, the service stays.
        watch.need(Need.Screen, false)
        assertEquals(1, phone.registered)
        watch.need(Need.Service, false)
        assertEquals(0, phone.registered)
        assertEquals(listOf(WIFI, null), told)
        // A change that was on its way when it stopped.
        phone.tell(MOBILE)
        assertEquals(listOf(WIFI, null), told)
        phone.network = null
        watch.need(Need.Screen, true)
        assertEquals(listOf(WIFI, null), told)
    }

    // Android calls back for much that changes nothing here, the signal's
    // strength first: each word to the core would draw the screen again.
    @Test
    fun onlyAChangeIsTold() {
        val phone = Phone(WIFI)
        val told = mutableListOf<Long?>()
        NetworkWatch(phone, told::add).need(Need.Service, true)
        repeat(3) { phone.tell(WIFI) }
        phone.tell(MOBILE)
        phone.tell(null)
        phone.tell(null)
        phone.tell(MOBILE)
        assertEquals(listOf(WIFI, MOBILE, null, MOBILE), told)
    }

    // A network of `transports`, as Android tells it right after `available`.
    private fun on(network: Long, vararg transports: Int, validated: Boolean = true) = DefaultNetwork().apply {
        available(network)
        capabilities(network, transports.toSet(), validated, suspended = false)
        addresses(network, setOf("10.0.0.2"))
    }

    // Whether what `change` does makes it another network to the core.
    private fun DefaultNetwork.changedBy(change: DefaultNetwork.() -> Unit): Boolean {
        val before = usable
        change()
        return usable != before
    }

    @Test
    fun theNetworkThatTookOverStays() {
        val state = DefaultNetwork()
        assertNull(state.usable)
        assertTrue(state.changedBy { available(WIFI) })
        assertTrue(state.changedBy { available(MOBILE) })
        assertFalse(state.changedBy { lost(WIFI) })
        assertNotNull(state.usable)
        state.lost(MOBILE)
        assertNull(state.usable)
        // The same one again, after a loss.
        assertTrue(state.changedBy { available(MOBILE) })
    }

    @Test
    fun aBlockedNetworkIsNone() {
        val state = DefaultNetwork()
        state.available(WIFI)
        state.blocked(WIFI, true)
        assertNull(state.usable)
        // Told again while it is still blocked.
        state.available(WIFI)
        assertNull(state.usable)
        state.blocked(WIFI, false)
        assertNotNull(state.usable)
        // What is said of another network does not count for this one, nor
        // the block of the last one for the next.
        assertFalse(state.changedBy { blocked(MOBILE, true) })
        state.blocked(WIFI, true)
        state.available(MOBILE)
        assertNotNull(state.usable)
    }

    // The default network is then the VPN, which stays the same one.
    @Test
    fun aNetworkThatChangesBeneathAVpnIsAChange() {
        val state = on(VPN, TRANSPORT_VPN, TRANSPORT_WIFI)
        assertTrue(state.changedBy { capabilities(VPN, setOf(TRANSPORT_VPN, TRANSPORT_CELLULAR), true, false) })
        // Out of the house's Wi-Fi and of the network, then back.
        assertFalse(state.changedBy { capabilities(VPN, setOf(TRANSPORT_VPN), true, false) })
        assertTrue(state.changedBy { capabilities(VPN, setOf(TRANSPORT_VPN, TRANSPORT_WIFI), true, false) })
    }

    @Test
    fun aNetworkThatStartsToWorkIsAChange() {
        // A captive portal, passed after the phone connected.
        val portal = on(WIFI, TRANSPORT_WIFI, validated = false)
        assertTrue(portal.changedBy { capabilities(WIFI, setOf(TRANSPORT_WIFI), true, false) })
        assertFalse(portal.changedBy { capabilities(WIFI, setOf(TRANSPORT_WIFI), false, false) })
        assertTrue(portal.changedBy { capabilities(WIFI, setOf(TRANSPORT_WIFI), true, false) })
        // Another address: what was open on the last one is dead.
        assertTrue(portal.changedBy { addresses(WIFI, setOf("10.0.0.3")) })
        assertFalse(portal.changedBy { addresses(WIFI, emptySet()) })
        assertTrue(portal.changedBy { addresses(WIFI, setOf("10.0.0.3")) })
    }

    // Android keeps the mobile network through a tunnel, and says that it
    // carries nothing meanwhile.
    @Test
    fun aSuspendedNetworkIsNone() {
        val state = on(MOBILE, TRANSPORT_CELLULAR)
        state.capabilities(MOBILE, setOf(TRANSPORT_CELLULAR), validated = true, suspended = true)
        assertNull(state.usable)
        state.capabilities(MOBILE, setOf(TRANSPORT_CELLULAR), validated = true, suspended = false)
        assertNotNull(state.usable)
        // The next network does not start suspended.
        state.capabilities(MOBILE, setOf(TRANSPORT_CELLULAR), validated = true, suspended = true)
        state.available(WIFI)
        assertNotNull(state.usable)
    }

    @Test
    fun whatSaysNothingNewIsNoChange() {
        // The first words on a network describe the one just told.
        val state = DefaultNetwork()
        state.available(WIFI)
        assertFalse(
            state.changedBy {
                capabilities(WIFI, setOf(TRANSPORT_WIFI), validated = true, suspended = false)
                addresses(WIFI, setOf("10.0.0.2", "fe80::1"))
            },
        )
        // A signal that moves comes as the same capabilities once more.
        assertFalse(state.changedBy { repeat(9) { capabilities(WIFI, setOf(TRANSPORT_WIFI), true, false) } })
        assertFalse(state.changedBy { addresses(WIFI, setOf("fe80::1")) })
        // A word on another network than the default one.
        assertFalse(
            state.changedBy {
                capabilities(MOBILE, setOf(TRANSPORT_CELLULAR), validated = true, suspended = true)
                addresses(MOBILE, setOf("10.9.9.9"))
            },
        )
    }
}
