package com.gorila.gsh.mobile.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Chat
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.Public
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.TaskAlt
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import com.gorila.gsh.mobile.R
import com.gorila.gsh.mobile.data.*

private data class Destination(val route: String, val label: Int, val icon: androidx.compose.ui.graphics.vector.ImageVector)

@Composable
fun GshApp(repository: GshRepository, requestFromLink: String? = null) {
    var darkTheme by remember { mutableStateOf(true) }
    val nav = rememberNavController()
    val vm: GshViewModel = viewModel(factory = GshViewModelFactory(repository))
    val state by vm.snapshot.collectAsState()
    val destinations = listOf(
        Destination("pair", R.string.nav_pairing, Icons.Default.Link),
        Destination("home", R.string.nav_home, Icons.Default.Home),
        Destination("requests", R.string.nav_requests, Icons.Default.TaskAlt),
        Destination("chat", R.string.nav_chat, Icons.Default.Chat),
        Destination("browser", R.string.nav_browser, Icons.Default.Public),
        Destination("settings", R.string.nav_settings, Icons.Default.Settings),
    )
    LaunchedEffect(requestFromLink) {
        if (!requestFromLink.isNullOrBlank()) nav.navigate("request/$requestFromLink")
    }
    val entry by nav.currentBackStackEntryAsState()
    GshTheme(dark = darkTheme) {
    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        bottomBar = {
            NavigationBar {
                destinations.forEach { destination ->
                    NavigationBarItem(
                        selected = entry?.destination?.route == destination.route,
                        onClick = { nav.navigate(destination.route) { popUpTo(nav.graph.findStartDestination().id) { saveState = true }; launchSingleTop = true; restoreState = true } },
                        icon = { Icon(destination.icon, contentDescription = stringResource(destination.label)) },
                        label = { Text(stringResource(destination.label)) },
                    )
                }
            }
        },
    ) { insets ->
        NavHost(navController = nav, startDestination = "home", modifier = Modifier.padding(insets)) {
            composable("pair") { PairingScreen(state, vm) }
            composable("home") { HomeScreen(state, onRequests = { nav.navigate("requests") }, onRetry = { vm.refresh() }) }
            composable("requests") { RequestsScreen(state, onRetry = { vm.refresh() }) { nav.navigate("request/${it.id}") } }
            composable("request/{id}", arguments = listOf(navArgument("id") { type = NavType.StringType })) { backStack ->
                val request = state.pending.firstOrNull { it.id == backStack.arguments?.getString("id") }
                RequestDetailScreen(request, vm, onBack = { nav.popBackStack() })
            }
            composable("chat") { ChatScreen(state, vm) }
            composable("browser") { BrowserScreen(state, vm) }
            composable("notifications") { NotificationsScreen() }
            composable("settings") { SettingsScreen(vm, darkTheme, { darkTheme = it }, onNotifications = { nav.navigate("notifications") }) }
        }
    }
    }
}

@Composable
private fun Page(title: String, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, style = MaterialTheme.typography.headlineSmall)
        content()
    }
}

@Composable
fun StateBlock(state: GshSnapshot, onRetry: () -> Unit) {
    if (state.loading) CircularProgressIndicator(Modifier.size(32.dp), strokeWidth = 3.dp)
    state.error?.let { message ->
        ElevatedCard(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.error_title), style = MaterialTheme.typography.titleMedium)
                Text(stringResource(if (message == "pair_code_invalid") R.string.pairing_error else R.string.generic_error))
                Button(onClick = onRetry, modifier = Modifier.heightIn(min = 48.dp)) { Text(stringResource(R.string.retry)) }
            }
        }
    }
}

@Composable
fun PairingScreen(state: GshSnapshot, vm: GshViewModel) {
    var code by remember { mutableStateOf("") }
    Page(stringResource(R.string.pair_title)) {
        Text(stringResource(R.string.pair_hint))
        CameraQrScanner(onCode = { code = it })
        OutlinedTextField(code, { code = it }, label = { Text(stringResource(R.string.pair_code)) }, modifier = Modifier.fillMaxWidth(), minLines = 1)
        Button(onClick = { vm.pair(code) }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) { Text(stringResource(R.string.pair_action)) }
        StateBlock(state) { vm.refresh() }
    }
}

@Composable
fun HomeScreen(state: GshSnapshot, onRequests: () -> Unit = {}, onRetry: () -> Unit = {}) {
    Page(stringResource(R.string.home_title)) {
        ElevatedCard(onClick = onRequests, modifier = Modifier.fillMaxWidth()) {
            Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(16.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.connection))
                Text(connectionLabel(state.connection), color = if (state.connection == ConnectionState.CONNECTED) MaterialTheme.colorScheme.secondary else MaterialTheme.colorScheme.error)
            }
        }
        if (state.pendingCount > 0) AssistChip(onClick = onRequests, label = { Text(stringResource(R.string.pending_count, state.pendingCount)) }, leadingIcon = { Icon(Icons.Default.Notifications, contentDescription = null) })
        if (state.workspaces.isEmpty()) Text(stringResource(R.string.no_workspaces))
        LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            items(state.workspaces, key = { it.id }) { workspace ->
                ElevatedCard(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(workspace.name, style = MaterialTheme.typography.titleMedium)
                        workspace.agents.forEach { agent ->
                            Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                val color = when (agent.state) { AgentState.WORKING -> MaterialTheme.colorScheme.primary; AgentState.NEEDS_YOU -> GshColors.darkWarn; AgentState.STOPPED -> MaterialTheme.colorScheme.outline }
                                Surface(Modifier.size(10.dp), shape = MaterialTheme.shapes.small, color = color) {}
                                Text(agent.name, Modifier.weight(1f))
                                Text(agentLabel(agent.state), color = color, style = MaterialTheme.typography.labelMedium)
                            }
                        }
                    }
                }
            }
        }
        StateBlock(state, onRetry)
    }
}

@Composable
fun RequestsScreen(state: GshSnapshot, onRetry: () -> Unit = {}, onSelect: (PendingRequest) -> Unit = {}) {
    Page(stringResource(R.string.requests_title)) {
        if (state.pending.isEmpty()) Text(stringResource(R.string.empty_requests))
        LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            items(state.pending, key = { it.id }) { request ->
                ElevatedCard(onClick = { onSelect(request) }, modifier = Modifier.fillMaxWidth()) {
                    Column(Modifier.fillMaxWidth().heightIn(min = 72.dp).padding(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(request.title, style = MaterialTheme.typography.titleMedium)
                        Text(request.detail, maxLines = 3)
                    }
                }
            }
        }
        StateBlock(state, onRetry)
    }
}

@Composable
fun RequestDetailScreen(request: PendingRequest?, vm: GshViewModel, onBack: () -> Unit = {}) {
    if (request == null) {
        Page(stringResource(R.string.requests_title)) { Text(stringResource(R.string.empty_requests)); TextButton(onClick = onBack) { Text(stringResource(R.string.accessibility_back)) } }
        return
    }
    var response by remember(request.id) { mutableStateOf("") }
    Page(when (request.kind) { RequestKind.PERMISSION -> stringResource(R.string.permission_request); RequestKind.QUESTION -> request.title; RequestKind.PLAN -> stringResource(R.string.plan_title) }) {
        Text(request.detail)
        request.diff?.let { CodeBlock(it) }
        when (request.kind) {
            RequestKind.PERMISSION -> Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Button(onClick = { vm.approve(request.id); onBack() }, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text(stringResource(R.string.approve)) }
                OutlinedButton(onClick = { vm.deny(request.id); onBack() }, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text(stringResource(R.string.deny)) }
            }
            RequestKind.QUESTION -> {
                request.options.forEach { option -> OutlinedButton(onClick = { vm.answer(request.id, option); onBack() }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) { Text(option) } }
                OutlinedTextField(response, { response = it }, label = { Text(stringResource(R.string.free_answer)) }, modifier = Modifier.fillMaxWidth())
                Button(onClick = { vm.answer(request.id, response); onBack() }, enabled = response.isNotBlank(), modifier = Modifier.heightIn(min = 48.dp)) { Text(stringResource(R.string.answer)) }
            }
            RequestKind.PLAN -> {
                OutlinedTextField(response, { response = it }, label = { Text(stringResource(R.string.adjustment_hint)) }, modifier = Modifier.fillMaxWidth(), minLines = 2)
                Button(onClick = { vm.planDecision(request.id, true); onBack() }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) { Text(stringResource(R.string.approve_plan)) }
                OutlinedButton(onClick = { vm.planDecision(request.id, false, response); onBack() }, enabled = response.isNotBlank(), modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) { Text(stringResource(R.string.request_adjustment)) }
            }
        }
        if (request.kind == RequestKind.PERMISSION) OutlinedButton(onClick = { vm.alwaysAllow(request.id); onBack() }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) { Text(stringResource(R.string.always_allow)) }
    }
}

@Composable
private fun CodeBlock(code: String) {
    Surface(color = MaterialTheme.colorScheme.surfaceVariant, shape = MaterialTheme.shapes.small) {
        Text(code, Modifier.fillMaxWidth().padding(12.dp), style = MaterialTheme.typography.bodySmall)
    }
}

@Composable
private fun connectionLabel(state: ConnectionState): String = when (state) {
    ConnectionState.CONNECTED -> stringResource(R.string.connected)
    ConnectionState.DISCONNECTED -> stringResource(R.string.disconnected)
    ConnectionState.CONNECTING -> stringResource(R.string.connecting)
    ConnectionState.RECONNECTING -> stringResource(R.string.reconnecting)
    ConnectionState.ERROR -> stringResource(R.string.connection_error)
}

@Composable
private fun agentLabel(state: AgentState): String = when (state) {
    AgentState.WORKING -> stringResource(R.string.working)
    AgentState.NEEDS_YOU -> stringResource(R.string.needs_you)
    AgentState.STOPPED -> stringResource(R.string.stopped)
}
