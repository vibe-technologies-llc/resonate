package org.resonate.android

import android.content.Context
import android.content.SharedPreferences
import java.io.File
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

data class EarlierInstall(val catalog: Boolean, val choices: Boolean, val folders: Boolean) {
    val any: Boolean
        get() = catalog || choices || folders

    companion object {
        val NONE = EarlierInstall(catalog = false, choices = false, folders = false)

        const val CATALOG = "documents.sqlite"
        val CHOICES = listOf("appearance", "library-features", "playback")

        fun of(context: Context): EarlierInstall =
            EarlierInstall(
                catalog = File(context.filesDir, CATALOG).exists(),
                choices =
                    CHOICES.any {
                        context.getSharedPreferences(it, Context.MODE_PRIVATE).all.isNotEmpty()
                    },
                folders = context.contentResolver.persistedUriPermissions.isNotEmpty(),
            )
    }
}

object Welcomes {
    const val WELCOMED = "welcomed"

    fun welcomed(stored: Boolean?, earlier: () -> EarlierInstall): Boolean = stored ?: earlier().any

    fun settles(stored: Boolean?): Boolean = stored == null
}

class Welcoming(private val storage: SharedPreferences, earlier: () -> EarlierInstall) {
    private val mutableShown: MutableStateFlow<Boolean>

    @Volatile private var welcomedBefore: Boolean

    @Volatile
    var returning: Boolean = false
        private set

    init {
        val stored = storage.storedFlag(Welcomes.WELCOMED)
        val welcomed = Welcomes.welcomed(stored, earlier)
        if (Welcomes.settles(stored))
            storage.edit().putBoolean(Welcomes.WELCOMED, welcomed).commit()
        welcomedBefore = welcomed
        mutableShown = MutableStateFlow(!welcomed)
    }

    val shown: StateFlow<Boolean> = mutableShown.asStateFlow()

    fun welcomed() {
        storage.edit().putBoolean(Welcomes.WELCOMED, true).apply()
        welcomedBefore = true
        returning = false
        mutableShown.value = false
    }

    fun again() {
        returning = welcomedBefore
        mutableShown.value = true
    }

    fun hide() {
        returning = false
        mutableShown.value = false
    }
}
