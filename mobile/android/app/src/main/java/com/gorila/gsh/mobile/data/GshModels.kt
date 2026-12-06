package com.gorila.gsh.mobile.data

import android.graphics.Bitmap

enum class ConnectionState { DISCONNECTED, CONNECTING, CONNECTED, RECONNECTING, ERROR }
enum class AgentState { WORKING, NEEDS_YOU, STOPPED }
enum class RequestKind { PERMISSION, QUESTION, PLAN }
enum class MessageTarget { CHAT, TERMINAL }

data class Agent(val id: String, val name: String, val state: AgentState)
data class Workspace(val id: String, val name: String, val agents: List<Agent>)
data class PendingRequest(
    val id: String,
    val agentId: String,
    val kind: RequestKind,
    val title: String,
    val detail: String,
    val options: List<String> = emptyList(),
    val diff: String? = null,
)
data class AgentMessage(val role: String, val markdown: String, val toolCall: String? = null)
data class BrowserFrame(val bitmap: Bitmap, val sequence: Long, val latencyMs: Long)
data class GshSnapshot(
    val connection: ConnectionState = ConnectionState.DISCONNECTED,
    val workspaces: List<Workspace> = emptyList(),
    val pending: List<PendingRequest> = emptyList(),
    val messages: Map<String, List<AgentMessage>> = emptyMap(),
    val frames: Map<String, BrowserFrame> = emptyMap(),
    val loading: Boolean = false,
    val error: String? = null,
) {
    val pendingCount: Int get() = pending.size
}
