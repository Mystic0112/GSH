package com.gorila.gsh.mobile.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.gorila.gsh.mobile.data.GshRepository
import com.gorila.gsh.mobile.data.GshSnapshot
import com.gorila.gsh.mobile.data.MessageTarget
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

class GshViewModel(private val repository: GshRepository) : ViewModel() {
    val snapshot: StateFlow<GshSnapshot> = repository.snapshot
    fun refresh() = viewModelScope.launch { repository.refresh() }
    fun pair(code: String) = viewModelScope.launch { repository.pair(code) }
    fun approve(id: String) = viewModelScope.launch { repository.approve(id) }
    fun deny(id: String) = viewModelScope.launch { repository.deny(id) }
    fun alwaysAllow(id: String) = viewModelScope.launch { repository.alwaysAllow(id) }
    fun answer(id: String, value: String) = viewModelScope.launch { repository.answer(id, value) }
    fun planDecision(id: String, approve: Boolean, adjustment: String = "") =
        viewModelScope.launch { repository.planDecision(id, approve, adjustment) }
    fun send(agentId: String, target: MessageTarget, text: String) =
        viewModelScope.launch { repository.sendMessage(agentId, target, text) }
    fun subscribeFrames(agentId: String, fps: Int, quality: Int) =
        viewModelScope.launch { repository.subscribeFrames(agentId, fps, quality) }
    fun unpair(deviceId: String) = viewModelScope.launch { repository.unpair(deviceId) }
}
