package org.resonate.android

import kotlin.math.abs
import kotlin.math.roundToInt

const val BALANCE_LEAST = -100
const val BALANCE_MOST = 100
const val BALANCE_CENTRE_DETENT = 3

fun snappedBalance(raw: Float): Byte {
    val rounded = raw.roundToInt().coerceIn(BALANCE_LEAST, BALANCE_MOST)
    return if (abs(rounded) <= BALANCE_CENTRE_DETENT) 0 else rounded.toByte()
}

class BalanceHold {
    private var held: Byte? = null

    fun preview(balance: Byte) {
        held = balance
    }

    fun take(): Byte? {
        val value = held
        held = null
        return value
    }

    fun clear() {
        held = null
    }
}
