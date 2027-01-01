package org.resonate.android

import org.resonate.android.nativecore.ServedService
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.nativecore.ServiceRoles

enum class ServiceRole(val kept: String) {
    STREAM("stream"),
    DOWNLOAD("download"),
}

enum class ServiceUse(val streams: Boolean, val downloads: Boolean) {
    STREAM_AND_DOWNLOAD(true, true),
    STREAM(true, false),
    DOWNLOAD(false, true),
    NOTHING(false, false),
}

val ServiceBackend.uses: List<ServiceUse>
    get() = ServiceUse.entries.filter { (offersStream || !it.streams) && (offersDownload || !it.downloads) }

val ServiceBackend.use: ServiceUse
    get() = ServiceUse.entries.first { it.streams == stream && it.downloads == download }

fun ServiceBackend.offers(role: ServiceRole): Boolean =
    when (role) {
        ServiceRole.STREAM -> offersStream
        ServiceRole.DOWNLOAD -> offersDownload
    }

fun ServiceBackend.leavesOn(role: ServiceRole): Boolean =
    when (role) {
        ServiceRole.STREAM -> stream
        ServiceRole.DOWNLOAD -> download
    }

fun List<ServiceRoles>.turned(scheme: String, role: ServiceRole, on: Boolean): List<ServiceRoles> {
    val held = firstOrNull { it.scheme == scheme } ?: ServiceRoles(scheme, stream = true, download = true)
    val chosen =
        when (role) {
            ServiceRole.STREAM -> held.copy(stream = on)
            ServiceRole.DOWNLOAD -> held.copy(download = on)
        }
    val others = filterNot { it.scheme == scheme }
    return if (chosen.everythingOn) others else others + chosen
}

fun List<ServiceRoles>.used(service: ServiceBackend, use: ServiceUse): List<ServiceRoles> =
    ServiceRole.entries.filter(service::offers).fold(this) { chosen, role ->
        chosen.turned(service.scheme, role, use.leavesOn(role))
    }

private fun ServiceUse.leavesOn(role: ServiceRole): Boolean =
    when (role) {
        ServiceRole.STREAM -> streams
        ServiceRole.DOWNLOAD -> downloads
    }

private val ServiceRoles.everythingOn: Boolean
    get() = stream && download

private fun schemeOf(uri: String): String = uri.substringBefore(':', "")

private fun List<ServedService>.serviceOf(uri: String): ServedService? =
    firstOrNull { it.scheme == schemeOf(uri) }

fun List<ServedService>.playSongsOf(uri: String): Boolean = serviceOf(uri)?.plays != false

fun List<ServedService>.downloadSongsOf(uri: String): Boolean = serviceOf(uri)?.downloads != false

object KeptServiceRoles {
    const val KEY = "service-roles"

    private const val BETWEEN_SERVICES = ","
    private const val BEFORE_ROLES = "="
    private const val NOTHING_ON = "none"
    private val scheme = Regex("[a-z0-9-]+")

    fun read(stored: String?): List<ServiceRoles> {
        if (stored.isNullOrEmpty()) return emptyList()
        val services = stored.split(BETWEEN_SERVICES).map { service(it) ?: return emptyList() }
        return services.takeIf { read -> read.distinctBy { it.scheme }.size == read.size }.orEmpty()
    }

    fun written(chosen: List<ServiceRoles>): String =
        chosen.filterNot { it.everythingOn }.joinToString(BETWEEN_SERVICES) { it.scheme + BEFORE_ROLES + leftOn(it) }

    private fun service(text: String): ServiceRoles? {
        val parts = text.split(BEFORE_ROLES)
        if (parts.size != 2 || !scheme.matches(parts[0])) return null
        return when (parts[1]) {
            ServiceRole.STREAM.kept -> ServiceRoles(parts[0], stream = true, download = false)
            ServiceRole.DOWNLOAD.kept -> ServiceRoles(parts[0], stream = false, download = true)
            NOTHING_ON -> ServiceRoles(parts[0], stream = false, download = false)
            else -> null
        }
    }

    private fun leftOn(service: ServiceRoles): String =
        when {
            service.stream -> ServiceRole.STREAM.kept
            service.download -> ServiceRole.DOWNLOAD.kept
            else -> NOTHING_ON
        }
}
