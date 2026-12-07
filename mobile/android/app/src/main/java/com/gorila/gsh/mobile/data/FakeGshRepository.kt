package com.gorila.gsh.mobile.data

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Color as AndroidColor
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update

class FakeGshRepository : GshRepository {
    private val mutable = MutableStateFlow(sampleSnapshot())
    override val snapshot: StateFlow<GshSnapshot> = mutable

    override suspend fun refresh() { mutable.update { it.copy(loading = false, error = null) } }
    override suspend fun approve(requestId: String) = removeRequest(requestId)
    override suspend fun deny(requestId: String) = removeRequest(requestId)
    override suspend fun alwaysAllow(requestId: String) = removeRequest(requestId)
    override suspend fun answer(requestId: String, value: String) = removeRequest(requestId)
    override suspend fun planDecision(requestId: String, approve: Boolean, adjustment: String) = removeRequest(requestId)

    override suspend fun sendMessage(agentId: String, target: MessageTarget, text: String) {
        if (text.isBlank()) return
        mutable.update { state ->
            val previous = state.messages[agentId].orEmpty()
            state.copy(messages = state.messages + (agentId to (previous + AgentMessage("user", text))))
        }
    }

    override suspend fun subscribeFrames(agentId: String, fps: Int, quality: Int) {
        mutable.update { state ->
            val sequence = (state.frames[agentId]?.sequence ?: 40L) + 1
            state.copy(frames = state.frames + (agentId to sampleFrame(sequence)))
        }
    }

    override suspend fun pair(code: String) {
        if (code.isBlank()) {
            mutable.update { it.copy(error = "pair_code_invalid") }
        } else {
            mutable.update { it.copy(connection = ConnectionState.CONNECTED, error = null) }
        }
    }

    override suspend fun unpair(deviceId: String) {
        mutable.update { it.copy(connection = ConnectionState.DISCONNECTED) }
    }

    private fun removeRequest(id: String) = mutable.update { state ->
        state.copy(pending = state.pending.filterNot { it.id == id })
    }

    companion object {
        private fun sampleSnapshot(): GshSnapshot {
            val workspaces = listOf(
                Workspace("gsh", "GSH Desktop", listOf(
                    Agent("api", "API refactor", AgentState.WORKING),
                    Agent("review", "Code review", AgentState.NEEDS_YOU),
                    Agent("docs", "Documentation", AgentState.STOPPED),
                )),
                Workspace("mobile", "Mobile app", listOf(
                    Agent("android", "Android client", AgentState.WORKING),
                    Agent("ios", "iOS client", AgentState.WORKING),
                )),
                Workspace("site", "Website", listOf(
                    Agent("design", "Design system", AgentState.NEEDS_YOU),
                )),
            )
            val requests = listOf(
                PendingRequest("req-bash", "review", RequestKind.PERMISSION, "Bash permission", "Run `cargo test -p gsh-mobile`", listOf("Allow", "Deny"), "+ 2 passed\\n- 1 pending"),
                PendingRequest("req-question", "design", RequestKind.QUESTION, "Choose a direction", "Should the new workspace card keep the compact layout?", listOf("Compact", "Spacious")),
                PendingRequest("req-plan", "review", RequestKind.PLAN, "Implementation plan", "1. Add repository contract\\n2. Implement Android screens\\n3. Verify navigation and states", listOf("Approve", "Adjust")),
            )
            val messages = mapOf("review" to listOf(
                AgentMessage("assistant", "The repository layer is ready. I found **two edge cases** in pairing.", "Read crates/mobile-core/src/pairing.rs"),
                AgentMessage("assistant", "```rust\\nif code.is_empty() {\\n    return Err(ClientError::InvalidTicket);\\n}\\n```"),
            ))
            return GshSnapshot(ConnectionState.CONNECTED, workspaces, requests, messages, mapOf("review" to sampleFrame(42)))
        }

        private fun sampleFrame(sequence: Long): BrowserFrame {
            val bitmap = Bitmap.createBitmap(640, 360, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bitmap)
            canvas.drawColor(AndroidColor.rgb(30, 33, 34))
            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = AndroidColor.rgb(63, 184, 104) }
            canvas.drawRoundRect(42f, 46f, 598f, 314f, 18f, 18f, paint)
            paint.color = AndroidColor.rgb(241, 245, 249)
            canvas.drawRoundRect(72f, 88f, 280f, 102f, 7f, 7f, paint)
            paint.color = AndroidColor.rgb(163, 172, 174)
            canvas.drawRoundRect(72f, 124f, 430f, 134f, 5f, 5f, paint)
            canvas.drawRoundRect(72f, 150f, 360f, 160f, 5f, 5f, paint)
            canvas.drawRoundRect(72f, 192f, 540f, 280f, 10f, 10f, paint)
            return BrowserFrame(bitmap, sequence, 34)
        }
    }
}
