package org.resonate.android

import android.app.Application
import android.content.Context
import androidx.test.runner.AndroidJUnitRunner
import androidx.test.uiautomator.Configurator

class WelcomedRunner : AndroidJUnitRunner() {
    private companion object {
        const val WAITS_FOR_IDLE_AT_MOST_MS = 1_500L
    }

    override fun callApplicationOnCreate(app: Application) {
        Configurator.getInstance().setWaitForIdleTimeout(WAITS_FOR_IDLE_AT_MOST_MS)
        app.getSharedPreferences("library-features", Context.MODE_PRIVATE)
            .edit()
            .putBoolean(Welcomes.WELCOMED, true)
            .commit()
        super.callApplicationOnCreate(app)
    }
}
