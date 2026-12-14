package com.yogesh.dray

import com.yogesh.dray.store.Server
import com.yogesh.dray.store.Via
import com.yogesh.dray.store.drawnShares
import com.yogesh.dray.store.drawsShares
import com.yogesh.dray.store.twinOf
import com.yogesh.dray.wire.Sharing
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Off holds on every route (#2177), and a server down but on still shows through another (#1404). */
class SharedTwinTest {
    private val mac = Server("MAC", "Mac", "ws://10.0.0.9:7777")
    private val vps = Server("VPS", "bot-vps", "ws://10.0.0.8:7777")
    private val ids = mapOf("MAC" to "mac-id", "VPS" to "vps-id")
    private val macViaVps = Via("VPS", "mac")

    private fun twin(servers: List<Server>, unreachable: Set<String> = emptySet(), identity: String? = "mac-id") =
        twinOf(macViaVps, identity, servers, unreachable) { ids[it] }

    @Test fun anOnTwinHoldsItsCopyBack() {
        assertEquals("MAC", twin(listOf(mac, vps)))
    }

    @Test fun anOffTwinStillHoldsItsCopyBack() {
        assertEquals("MAC", twin(listOf(mac.copy(on = false), vps)))
    }

    @Test fun aTwinDownButOnLetsItsCopyThrough() {
        assertNull(twin(listOf(mac, vps), unreachable = setOf("MAC")))
    }

    @Test fun anOffTwinHoldsEvenIfLastSeenFailing() {
        assertEquals("MAC", twin(listOf(mac.copy(on = false), vps), unreachable = setOf("MAC")))
    }

    @Test fun noTwinWithoutAKnownIdentityOrAMatch() {
        assertNull(twin(listOf(mac, vps), identity = null))
        assertNull(twin(listOf(mac, vps), identity = "someone-else"))
    }

    @Test fun neitherTheSharerNorACopyIsATwin() {
        assertNull(twinOf(Via("MAC", "x"), "mac-id", listOf(mac, vps), emptySet()) { ids[it] })
        val copy = Server("COPY", "Mac", vps.url, via = Via("OTHER", "mac"))
        assertNull(twinOf(macViaVps, "mac-id", listOf(copy, vps), emptySet()) { if (it == "COPY") "mac-id" else ids[it] })
    }

    /** Removing Mac while bot-vps is off: no copy can take its push handle over, so it must unregister. */
    @Test fun anOffSharersKeptListOffersNoCopy() {
        val shared = mapOf("VPS" to listOf(Sharing.Machine("mac", "Mac")))
        assertEquals(listOf(macViaVps), drawnShares(shared, listOf(mac, vps)))
        assertEquals(emptyList<Via>(), drawnShares(shared, listOf(mac, vps.copy(on = false))))
        assertEquals(emptyList<Via>(), drawnShares(shared, listOf(mac)))
    }

    @Test fun anOffServerDrawsNoShares() {
        assertTrue(drawsShares(mac))
        assertFalse(drawsShares(mac.copy(on = false)))
        assertFalse(drawsShares(mac.copy(via = macViaVps)))
    }
}
