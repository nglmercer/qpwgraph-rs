package io.qpwgraph.relay

import android.media.AudioAttributes

enum class CaptureSource {
    MICROPHONE,
    DEVICE_PLAYBACK,
}

const val DEFAULT_HOST_PORT = 48123

/** Default channel count for the Android platform audio endpoints.
 * Stereo is the quality default — device-playback capture keeps left/right
 * separation and both AudioRecord/AudioTrack accept the stereo masks — while
 * the mono geometry stays valid for callers that ask for it. */
const val ANDROID_AUDIO_CHANNELS = 2
const val PCM16_BYTES_PER_SAMPLE = 2

/** Audio geometry copied into the foreground service start request. */
data class AudioGeometry(
    val sampleRate: Int,
    val channels: Int,
    val frameMs: Int,
)

/** Validate the platform audio shape before a service or JNI worker starts. */
fun validateAndroidAudioGeometry(geometry: AudioGeometry) {
    require(geometry.channels == 1 || geometry.channels == 2) {
        "Android relay audio supports mono or stereo, got ${geometry.channels} channels"
    }
    val frames = audioFrameCount(geometry.sampleRate, geometry.frameMs)
    pcm16BufferBytes(frames, geometry.channels)
}


fun clientRoleEmits(role: String): Boolean = role.equals("emit", ignoreCase = true)

fun clientRoleReceives(role: String): Boolean = role.equals("receive", ignoreCase = true)

fun isOneWayAudioRole(role: String): Boolean =
    clientRoleEmits(role) != clientRoleReceives(role)


fun audioFrameCount(sampleRate: Int, frameMs: Int): Int {
    require(sampleRate > 0 && frameMs > 0) { "audio geometry must be positive" }
    val frames = sampleRate.toLong() * frameMs.toLong() / 1000L
    require(frames in 1..Int.MAX_VALUE) { "audio frame count is out of range" }
    return frames.toInt()
}

/** Byte count expected by AudioRecord/AudioTrack for PCM16 interleaved data. */
fun pcm16BufferBytes(frames: Int, channels: Int = ANDROID_AUDIO_CHANNELS): Int {
    require(frames > 0 && channels > 0) { "PCM geometry must be positive" }
    val bytes = frames.toLong() * channels.toLong() * PCM16_BYTES_PER_SAMPLE
    require(bytes <= Int.MAX_VALUE) { "PCM buffer is too large" }
    return bytes.toInt()
}


/** One usable local IPv4 link, ranked best-first by the native layer. */
data class LocalLinkInfo(
    val name: String,
    val addr: String,
    val kind: String,
)

/** A relay host seen on the local network during discovery. */
data class DiscoveredPeer(
    val id: String,
    val name: String,
    val address: String,
    /** Discovery hint only; authentication still proves the peer identity. */
    val link: String = "",

)

data class TrustedRelayPeer(
    val peerId: String,
    val secret: String,
    val name: String = "",
    val address: String = "",
) {
    override fun toString(): String =
        "TrustedRelayPeer(peerId=$peerId, name=$name, address=$address)"
}

/** Metadata shown in management UI; it intentionally contains no secret. */
data class TrustedRelayPeerSummary(
    val peerId: String,
    val name: String,
    val address: String,
)

/** One live session on the local host. */
data class RelaySessionInfo(
    val id: Long,
    val name: String,
    val address: String,
    val sending: Boolean,
    val receiving: Boolean,
    val transport: String = "",
    val link: String = "",
    val controlState: String = "",
    val audioChannelState: String = "",
    val trusted: Boolean = false,
)


/** Playback capture must never feed this app's own AudioTrack back to itself. */
data class PlaybackCapturePolicy(
    val includedUsages: Set<Int>,
    val excludedUids: Set<Int>,
)

fun playbackCapturePolicy(applicationUid: Int): PlaybackCapturePolicy {
    require(applicationUid >= 0) { "application UID must not be negative" }
    return PlaybackCapturePolicy(
        includedUsages = setOf(
            AudioAttributes.USAGE_MEDIA,
            AudioAttributes.USAGE_GAME,
            AudioAttributes.USAGE_UNKNOWN,
        ),
        excludedUids = setOf(applicationUid),
    )
}
