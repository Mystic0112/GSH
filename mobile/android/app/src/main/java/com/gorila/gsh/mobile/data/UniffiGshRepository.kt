package com.gorila.gsh.mobile.data

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** Adapter boundary for generated UniFFI bindings. See MobileClient TODO below. */
class UniffiGshRepository : GshRepository {
    private val mutable = MutableStateFlow(GshSnapshot(loading = true))
    override val snapshot: StateFlow<GshSnapshot> = mutable

    // TODO(bindings): crates/mobile-core/src/lib.rs is not present yet in this checkout.
    // Once MobileClient exists, map its snapshot/event stream to GshSnapshot here;
    // generated Kotlin bindings are produced only by mobile/scripts/build-android.sh.
    override suspend fun refresh() = unavailable()
    override suspend fun approve(requestId: String) = unavailable()
    override suspend fun deny(requestId: String) = unavailable()
    override suspend fun alwaysAllow(requestId: String) = unavailable()
    override suspend fun answer(requestId: String, value: String) = unavailable()
    override suspend fun planDecision(requestId: String, approve: Boolean, adjustment: String) = unavailable()
    override suspend fun sendMessage(agentId: String, target: MessageTarget, text: String) = unavailable()
    override suspend fun subscribeFrames(agentId: String, fps: Int, quality: Int) = unavailable()
    override suspend fun pair(code: String) = unavailable()
    override suspend fun unpair(deviceId: String) = unavailable()

    private fun unavailable(): Nothing = error("UniFFI MobileClient bindings are not generated yet")
}
