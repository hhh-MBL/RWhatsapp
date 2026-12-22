package com.rwhatsapp.viewonce.data

import androidx.room.ColumnInfo
import androidx.room.Entity
import androidx.room.ForeignKey
import androidx.room.Index
import androidx.room.PrimaryKey

enum class CaptureKind {
    IMAGE,
    VIDEO,
    AUDIO,
    DOC
}

enum class CaptureState {
    PENDING,
    DOWNLOADING,
    STORED,
    STUB,
    FAILED
}

@Entity(
    tableName = "captures",
    indices = [
        Index(value = ["chat_jid", "message_id"], unique = true),
        Index(value = ["ts"])
    ]
)
data class CaptureEntity(
    @PrimaryKey(autoGenerate = true)
    val id: Long = 0,
    @ColumnInfo(name = "chat_jid")
    val chatJid: String,
    @ColumnInfo(name = "message_id")
    val messageId: String,
    val kind: CaptureKind,
    val mime: String,
    @ColumnInfo(name = "size_bytes")
    val sizeBytes: Long = 0L,
    val ts: Long,
    @ColumnInfo(name = "media_store_uri")
    val mediaStoreUri: String? = null,
    @ColumnInfo(name = "local_path")
    val localPath: String? = null,
    val sha256: String? = null,
    val state: CaptureState,
    val error: String? = null,
    val attempts: Int = 0
)

@Entity(tableName = "chats")
data class ChatEntity(
    @PrimaryKey
    val jid: String,
    @ColumnInfo(name = "display_name")
    val displayName: String,
    @ColumnInfo(name = "notify_enabled")
    val notifyEnabled: Boolean = true
)

@Entity(
    tableName = "capture_extras",
    foreignKeys = [
        ForeignKey(
            entity = CaptureEntity::class,
            parentColumns = ["id"],
            childColumns = ["capture_id"],
            onDelete = ForeignKey.CASCADE
        )
    ]
)
data class CaptureExtrasEntity(
    @PrimaryKey
    @ColumnInfo(name = "capture_id")
    val captureId: Long,
    @ColumnInfo(name = "duration_secs")
    val durationSecs: Int? = null,
    val waveform: ByteArray? = null,
    @ColumnInfo(name = "direct_path")
    val directPath: String? = null,
    @ColumnInfo(name = "media_key_b64")
    val mediaKeyB64: String? = null,
    @ColumnInfo(name = "file_enc_sha256_b64")
    val fileEncSha256B64: String? = null,
    @ColumnInfo(name = "file_sha256_b64")
    val fileSha256B64: String? = null,
    @ColumnInfo(name = "static_url")
    val staticUrl: String? = null,
    @ColumnInfo(name = "file_length")
    val fileLength: Long = 0L
) {
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is CaptureExtrasEntity) return false
        return captureId == other.captureId &&
            durationSecs == other.durationSecs &&
            waveform.contentEquals(other.waveform) &&
            directPath == other.directPath
    }

    override fun hashCode(): Int = captureId.hashCode()
}
