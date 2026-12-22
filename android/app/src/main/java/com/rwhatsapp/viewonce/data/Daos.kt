package com.rwhatsapp.viewonce.data

import androidx.room.Dao
import androidx.room.Embedded
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.Query
import androidx.room.Relation
import androidx.room.Transaction
import kotlinx.coroutines.flow.Flow

data class CaptureWithDetails(
    @Embedded val capture: CaptureEntity,
    @Relation(
        parentColumn = "chat_jid",
        entityColumn = "jid"
    )
    val chat: ChatEntity?,
    @Relation(
        parentColumn = "id",
        entityColumn = "capture_id"
    )
    val extras: CaptureExtrasEntity?
)

@Dao
interface CaptureDao {
    @Transaction
    @Query("SELECT * FROM captures WHERE state != 'STUB' ORDER BY ts DESC")
    fun observeActive(): Flow<List<CaptureWithDetails>>

    @Transaction
    @Query("SELECT * FROM captures ORDER BY ts DESC")
    fun observeAll(): Flow<List<CaptureWithDetails>>

    @Transaction
    @Query("SELECT * FROM captures WHERE id = :id LIMIT 1")
    fun observeById(id: Long): Flow<CaptureWithDetails?>

    @Transaction
    @Query("SELECT * FROM captures WHERE id = :id LIMIT 1")
    suspend fun getById(id: Long): CaptureWithDetails?

    @Query("SELECT * FROM captures WHERE chat_jid = :chatJid AND message_id = :messageId LIMIT 1")
    suspend fun findByKey(chatJid: String, messageId: String): CaptureEntity?

    @Query("SELECT COUNT(*) FROM captures WHERE state IN ('PENDING', 'DOWNLOADING')")
    fun observePendingCount(): Flow<Int>

    @Query("SELECT COALESCE(SUM(size_bytes), 0) FROM captures WHERE state = 'STORED'")
    fun observeTotalStoredBytes(): Flow<Long>

    @Query("SELECT * FROM captures WHERE state IN ('PENDING', 'FAILED')")
    suspend fun listIncomplete(): List<CaptureEntity>

    @Query("SELECT * FROM captures WHERE state = 'STUB' OR (state = 'FAILED' AND error LIKE '%resend%') ORDER BY ts DESC")
    suspend fun listRecoverable(): List<CaptureEntity>

    @Query(
        """
        SELECT * FROM captures
        WHERE (state = 'STUB' OR (state = 'FAILED' AND error LIKE '%resend%'))
          AND (error IS NULL OR error NOT LIKE '%PDO sent%')
        ORDER BY ts DESC
        LIMIT :limit
        """
    )
    suspend fun listUnrequestedRecoverable(limit: Int): List<CaptureEntity>

    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertIgnore(capture: CaptureEntity): Long

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun upsertExtras(extras: CaptureExtrasEntity)

    @Query(
        "UPDATE captures SET state = :state, error = :error, attempts = attempts + 1 WHERE id = :id"
    )
    suspend fun markAttemptState(id: Long, state: CaptureState, error: String?)

    @Query(
        """
        UPDATE captures
        SET state = 'STORED',
            local_path = :localPath,
            media_store_uri = :mediaStoreUri,
            sha256 = :sha256,
            size_bytes = :sizeBytes,
            error = NULL
        WHERE id = :id
        """
    )
    suspend fun markStored(
        id: Long,
        localPath: String,
        mediaStoreUri: String?,
        sha256: String,
        sizeBytes: Long
    )

    @Query("UPDATE captures SET media_store_uri = :uri WHERE id = :id")
    suspend fun updateMediaStoreUri(id: Long, uri: String)

    @Query("DELETE FROM captures")
    suspend fun deleteAll()

    @Query("DELETE FROM captures WHERE state = 'STUB' AND local_path IS NULL")
    suspend fun deleteAllStubs(): Int
}

@Dao
interface ChatDao {
    @Query("SELECT * FROM chats ORDER BY display_name ASC")
    fun observeAll(): Flow<List<ChatEntity>>

    @Query("SELECT * FROM chats ORDER BY display_name ASC")
    suspend fun listAll(): List<ChatEntity>

    @Query("SELECT * FROM chats WHERE jid = :jid LIMIT 1")
    suspend fun getByJid(jid: String): ChatEntity?

    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertIgnore(chat: ChatEntity): Long

    @Query("UPDATE chats SET display_name = :displayName WHERE jid = :jid")
    suspend fun updateName(jid: String, displayName: String)

    @Query("UPDATE chats SET notify_enabled = :enabled WHERE jid = :jid")
    suspend fun setNotifyEnabled(jid: String, enabled: Boolean)

    @Query("DELETE FROM chats")
    suspend fun deleteAll()

    @Query("DELETE FROM chats WHERE jid NOT IN (SELECT DISTINCT chat_jid FROM captures)")
    suspend fun deleteOrphanChats(): Int
}
