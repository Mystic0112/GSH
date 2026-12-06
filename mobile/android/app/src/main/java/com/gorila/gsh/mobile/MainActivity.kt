package com.gorila.gsh.mobile

import android.os.Bundle
import androidx.compose.runtime.mutableStateOf
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import com.gorila.gsh.mobile.ui.GshApp

class MainActivity : ComponentActivity() {
    private val requestDeepLink = mutableStateOf<String?>(null)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestDeepLink.value = intent?.data?.getQueryParameter("request")
        setContent {
            GshApp((application as GshApplication).repository, requestDeepLink.value)
        }
    }

    override fun onNewIntent(intent: android.content.Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        requestDeepLink.value = intent.data?.getQueryParameter("request")
    }
}
