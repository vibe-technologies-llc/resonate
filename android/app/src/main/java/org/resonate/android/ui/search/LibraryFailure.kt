package org.resonate.android.ui.search

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

class LibraryFailure {
    private val failed = MutableStateFlow<String?>(null)

    val query: StateFlow<String?> = failed.asStateFlow()

    fun failed(asked: String, typed: String) {
        if (asked == typed) failed.value = asked
    }

    fun forget() {
        failed.value = null
    }
}
