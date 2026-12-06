package com.gorila.gsh.mobile

import android.app.Application
import com.gorila.gsh.mobile.data.FakeGshRepository
import com.gorila.gsh.mobile.data.GshRepository
import com.gorila.gsh.mobile.notifications.GshNotifications

class GshApplication : Application() {
    lateinit var repository: GshRepository
        private set

    override fun onCreate() {
        super.onCreate()
        repository = FakeGshRepository()
        GshNotifications.createChannel(this)
    }
}
