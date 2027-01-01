package org.resonate.android

import java.lang.reflect.InvocationHandler
import java.lang.reflect.Proxy
import org.resonate.android.nativecore.MobilePlayerInterface
import org.resonate.android.nativecore.Snapshot
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.Transport

fun nativeAnswering(answer: (call: String, args: List<Any?>) -> Any?): MobilePlayerInterface =
    Proxy.newProxyInstance(
        MobilePlayerInterface::class.java.classLoader,
        arrayOf(MobilePlayerInterface::class.java),
        InvocationHandler { _, method, args -> answer(method.name, args.orEmpty().toList()) },
    ) as MobilePlayerInterface

fun nativeUnanswered(): MobilePlayerInterface =
    nativeAnswering { call, _ -> throw AssertionError("Nothing asks $call here") }

fun heardTrack(uri: String, title: String = "", artist: String = "", live: Boolean = false, durationMs: ULong = 0uL) =
    Track(
        id = 0uL,
        uri = uri,
        name = "",
        title = title,
        artist = artist,
        album = "",
        durationMs = durationMs,
        rate = 0u,
        codec = "",
        favourite = false,
        albumArtist = "",
        genre = "",
        date = "",
        trackNumber = null,
        discNumber = null,
        bits = null,
        channels = 0u,
        recording = null,
        release = null,
        artistMbid = null,
        artRevision = 0uL,
        queueId = 7uL,
        live = live,
    )

fun heardSnapshot(transport: Transport, current: Track?, live: Boolean = false, seekable: Boolean = true) =
    Snapshot(
        transport = transport,
        current = current,
        queueIndex = 0u,
        positionMs = 0uL,
        durationMs = current?.durationMs ?: 0uL,
        volume = 1f,
        shuffle = false,
        repeat = 0u,
        outputRate = 48_000u,
        underruns = 0uL,
        failure = null,
        sleep = null,
        sleepRemainingMs = null,
        queueRevision = 0uL,
        catalogRevision = 0uL,
        live = live,
        seekable = seekable,
    )
