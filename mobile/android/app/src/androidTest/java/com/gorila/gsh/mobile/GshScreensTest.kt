package com.gorila.gsh.mobile

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.assertExists
import com.gorila.gsh.mobile.data.FakeGshRepository
import com.gorila.gsh.mobile.data.RequestKind
import com.gorila.gsh.mobile.ui.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import androidx.test.ext.junit.runners.AndroidJUnit4

@RunWith(AndroidJUnit4::class)
class GshScreensTest {
    @get:Rule val compose = createComposeRule()
    private val repository = FakeGshRepository()
    private val state get() = repository.snapshot.value
    private val vm get() = GshViewModel(repository)

    @Test fun pairingScreenRenders() { compose.setContent { GshTheme { PairingScreen(state, vm) } }; compose.onNodeWithText("Pair with GSH Desktop").assertExists() }
    @Test fun agentsScreenRendersWorkspaces() { compose.setContent { GshTheme { HomeScreen(state) } }; compose.onNodeWithText("GSH Desktop").assertExists() }
    @Test fun requestsScreenRendersPendingItems() { compose.setContent { GshTheme { RequestsScreen(state) } }; compose.onNodeWithText("Bash permission").assertExists() }
    @Test fun permissionScreenRendersActions() { compose.setContent { GshTheme { RequestDetailScreen(state.pending.first { it.kind == RequestKind.PERMISSION }, vm) } }; compose.onNodeWithText("Always allow").assertExists() }
    @Test fun questionScreenRendersOptions() { compose.setContent { GshTheme { RequestDetailScreen(state.pending.first { it.kind == RequestKind.QUESTION }, vm) } }; compose.onNodeWithText("Compact").assertExists() }
    @Test fun planScreenRendersDecision() { compose.setContent { GshTheme { RequestDetailScreen(state.pending.first { it.kind == RequestKind.PLAN }, vm) } }; compose.onNodeWithText("Approve plan").assertExists() }
    @Test fun chatScreenRendersMarkdownConversation() { compose.setContent { GshTheme { ChatScreen(state, vm) } }; compose.onNodeWithText("The repository layer is ready. I found **two edge cases** in pairing.").assertExists() }
    @Test fun browserScreenRendersFrameMetadata() { compose.setContent { GshTheme { BrowserScreen(state, vm) } }; compose.onNodeWithText("Frame 42 · 34 ms").assertExists() }
    @Test fun notificationsScreenRendersChannel() { compose.setContent { GshTheme { NotificationsScreen() } }; compose.onNodeWithText("Agent requests").assertExists() }
    @Test fun settingsScreenRendersDeviceAndLanguageOptions() { compose.setContent { GshTheme { SettingsScreen(vm) } }; compose.onNodeWithText("Paired devices").assertExists() }
}
