package org.resonate.android.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue

@Stable
class Selection<K : Any> {
    var chosen by mutableStateOf<Set<K>>(emptySet())
        private set

    val active: Boolean
        get() = chosen.isNotEmpty()

    val count: Int
        get() = chosen.size

    operator fun contains(key: K): Boolean = key in chosen

    fun begin(key: K) {
        chosen = chosen + key
    }

    fun toggle(key: K) {
        chosen = if (key in chosen) chosen - key else chosen + key
    }

    fun selectAll(keys: Collection<K>) {
        chosen = keys.toSet()
    }

    fun clear() {
        if (chosen.isNotEmpty()) chosen = emptySet()
    }

    fun retain(keys: Collection<K>) {
        if (chosen.isEmpty()) return
        val kept = HashSet<K>(chosen.size)
        for (key in keys) {
            if (key in chosen) {
                kept.add(key)
                if (kept.size == chosen.size) return
            }
        }
        chosen = kept
    }

    fun <T> retain(items: List<T>, keyOf: (T) -> K) {
        if (chosen.isEmpty()) return
        val kept = HashSet<K>(chosen.size)
        for (item in items) {
            val key = keyOf(item)
            if (key in chosen) {
                kept.add(key)
                if (kept.size == chosen.size) return
            }
        }
        chosen = kept
    }

    fun everyOf(keys: Collection<K>): Boolean = keys.isNotEmpty() && chosen.containsAll(keys)

    fun <T> picked(items: List<T>, keyOf: (T) -> K): List<T> = items.filter { keyOf(it) in chosen }

    fun row(key: K): RowSelection =
        RowSelection(
            selecting = active,
            selected = key in chosen,
            owner = this,
            key = key,
            toggle = { toggle(key) },
            begin = { begin(key) },
        )
}

@Stable
class RowSelection(
    val selecting: Boolean,
    val selected: Boolean,
    private val owner: Any?,
    private val key: Any?,
    val toggle: () -> Unit,
    val begin: () -> Unit,
) {
    constructor(
        selecting: Boolean,
        selected: Boolean,
        toggle: () -> Unit,
        begin: () -> Unit,
    ) : this(selecting, selected, null, null, toggle, begin)

    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is RowSelection) return false
        return selecting == other.selecting &&
            selected == other.selected &&
            (if (owner != null || other.owner != null) owner === other.owner && key == other.key
            else toggle == other.toggle && begin == other.begin)
    }

    override fun hashCode(): Int {
        var result = selecting.hashCode()
        result = 31 * result + selected.hashCode()
        if (owner != null) {
            result = 31 * result + System.identityHashCode(owner)
            result = 31 * result + key.hashCode()
        } else {
            result = 31 * result + toggle.hashCode()
            result = 31 * result + begin.hashCode()
        }
        return result
    }
}

@Composable fun <K : Any> rememberSelection(): Selection<K> = remember { Selection() }
