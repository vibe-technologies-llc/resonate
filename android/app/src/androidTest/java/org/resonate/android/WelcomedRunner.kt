package org.resonate.android

import android.app.Application
import android.content.Context
import androidx.test.runner.AndroidJUnitRunner

class WelcomedRunner : AndroidJUnitRunner() {
    override fun callApplicationOnCreate(app: Application) {
        app.getSharedPreferences("library-features", Context.MODE_PRIVATE)
            .edit()
            .putBoolean(Welcomes.WELCOMED, true)
            .commit()
        super.callApplicationOnCreate(app)
    }
}
