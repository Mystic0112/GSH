package com.gorila.gsh.mobile.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import coil.compose.AsyncImage
import com.gorila.gsh.mobile.R
import com.gorila.gsh.mobile.data.GshSnapshot
import com.gorila.gsh.mobile.data.MessageTarget

@Composable
fun ChatScreen(state: GshSnapshot, vm: GshViewModel) {
    var text by remember { mutableStateOf("") }
    var target by remember { mutableStateOf(MessageTarget.CHAT) }
    val agentId = state.messages.keys.firstOrNull() ?: state.workspaces.firstOrNull()?.agents?.firstOrNull()?.id.orEmpty()
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(stringResource(R.string.chat_title), style = MaterialTheme.typography.headlineSmall)
        StateBlock(state) { vm.refresh() }
        val messages = state.messages[agentId].orEmpty()
        if (messages.isEmpty()) Text(stringResource(R.string.no_messages))
        LazyColumn(Modifier.weight(1f, fill = true), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            items(messages) { message ->
                ElevatedCard(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        MarkdownMessage(message.markdown)
                        message.toolCall?.let { AssistChip(onClick = {}, label = { Text(it) }) }
                    }
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(selected = target == MessageTarget.CHAT, onClick = { target = MessageTarget.CHAT }, label = { Text(stringResource(R.string.send_to_chat)) })
            FilterChip(selected = target == MessageTarget.TERMINAL, onClick = { target = MessageTarget.TERMINAL }, label = { Text(stringResource(R.string.send_to_terminal)) })
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(text, { text = it }, label = { Text(stringResource(R.string.chat_input)) }, modifier = Modifier.weight(1f), minLines = 1, maxLines = 4)
            Button(onClick = { vm.send(agentId, target, text); text = "" }, enabled = agentId.isNotBlank() && text.isNotBlank(), modifier = Modifier.heightIn(min = 48.dp)) { Text(stringResource(R.string.send)) }
        }
    }
}

@Composable
private fun MarkdownMessage(markdown: String) {
    val blocks = markdown.split("```")
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        blocks.forEachIndexed { index, block ->
            if (block.isBlank()) return@forEachIndexed
            if (index % 2 == 1) {
                Surface(color = MaterialTheme.colorScheme.surfaceVariant, shape = MaterialTheme.shapes.small) {
                    Text(block.trim().substringAfter('\n', block).trim(), Modifier.fillMaxWidth().padding(10.dp), style = MaterialTheme.typography.bodySmall)
                }
            } else Text(block.trim())
        }
    }
}

@Composable
fun BrowserScreen(state: GshSnapshot, vm: GshViewModel) {
    var fps by remember { mutableFloatStateOf(5f) }
    var quality by remember { mutableFloatStateOf(70f) }
    val agentId = state.frames.keys.firstOrNull() ?: state.workspaces.firstOrNull()?.agents?.firstOrNull()?.id.orEmpty()
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(stringResource(R.string.browser_title), style = MaterialTheme.typography.headlineSmall)
        StateBlock(state) { vm.refresh() }
        val frame = state.frames[agentId]
        if (frame != null) {
            AsyncImage(model = frame.bitmap, contentDescription = stringResource(R.string.browser_title), modifier = Modifier.fillMaxWidth().heightIn(min = 180.dp, max = 360.dp))
            Text(stringResource(R.string.frame_status, frame.sequence.toInt(), frame.latencyMs))
        } else Text(stringResource(R.string.select_agent))
        Text(stringResource(R.string.frame_fps))
        Slider(fps, { fps = it }, valueRange = 1f..20f)
        Text(stringResource(R.string.frame_quality))
        Slider(quality, { quality = it }, valueRange = 20f..100f)
        Button(onClick = { if (agentId.isNotBlank()) vm.subscribeFrames(agentId, fps.toInt(), quality.toInt()) }, enabled = agentId.isNotBlank(), modifier = Modifier.heightIn(min = 48.dp)) { Text(stringResource(R.string.retry)) }
        Text(stringResource(R.string.browser_touch_todo), style = MaterialTheme.typography.bodySmall)
    }
}
