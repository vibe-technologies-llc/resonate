package org.resonate.android.lab

const val PHONE = "w360dp-h760dp-normal-long-notround-any-hdpi-keyshidden-nonav"

enum class Shade(val dark: Boolean) {
    LIGHT(false),
    DARK(true),
}

fun shotsOf(scenes: List<String>): List<Array<Any>> =
    scenes.flatMap { scene -> Shade.entries.map { shade -> arrayOf<Any>(scene, shade) } }

fun shotName(screen: String, scene: String, shade: Shade) =
    "$screen-$scene-${shade.name.lowercase()}.png"
