package com.gorila.gsh.mobile.data

import kotlinx.coroutines.flow.StateFlow

interface GshRepository {
    val snapshot: StateFlow<GshSnapshot>
    suspend fun refresh()
    suspend fun approve(requestId: String)
    suspend fun deny(requestId: String)
    suspend fun alwaysAllow(requestId: String)
    suspend fun answer(requestId: String, value: String)
    suspend fun planDecision(requestId: String, approve: Boolean, adjustment: String = "")
    suspend fun sendMessage(agentId: String, target: MessageTarget, text: String)
    suspend fun subscribeFrames(agentId: String, fps: Int, quality: Int)
    suspend fun pair(code: String)
    suspend fun unpair(deviceId: String)
}
