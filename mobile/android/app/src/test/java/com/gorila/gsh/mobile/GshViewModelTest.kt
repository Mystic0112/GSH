package com.gorila.gsh.mobile

import com.gorila.gsh.mobile.data.FakeGshRepository
import com.gorila.gsh.mobile.data.MessageTarget
import com.gorila.gsh.mobile.ui.GshViewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class GshViewModelTest {
    private val repository = FakeGshRepository()

    @Before fun setUp() { Dispatchers.setMain(StandardTestDispatcher()) }
    @After fun tearDown() { Dispatchers.resetMain() }

    @Test fun permissionActionsRemovePendingRequest() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        val vm = GshViewModel(repository)
        vm.approve("req-bash")
        advanceUntilIdle()
        assertTrue(repository.snapshot.value.pending.none { it.id == "req-bash" })
    }

    @Test fun answerAndPlanDecisionRemoveTheirRequests() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        val vm = GshViewModel(repository)
        vm.answer("req-question", "Compact")
        vm.planDecision("req-plan", false, "Keep the plan concise")
        advanceUntilIdle()
        assertEquals(0, repository.snapshot.value.pending.size)
    }

    @Test fun sendingMessageAndSubscribingFramesUpdateSnapshot() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        val vm = GshViewModel(repository)
        vm.send("review", MessageTarget.CHAT, "Looks good")
        vm.subscribeFrames("review", 5, 70)
        advanceUntilIdle()
        assertEquals("Looks good", repository.snapshot.value.messages["review"]?.lastOrNull()?.markdown)
        assertEquals(43L, repository.snapshot.value.frames["review"]?.sequence)
    }
}
