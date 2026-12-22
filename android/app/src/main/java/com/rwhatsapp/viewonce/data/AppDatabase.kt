package com.rwhatsapp.viewonce.data

import android.content.Context
import androidx.room.Database
import androidx.room.Room
import androidx.room.RoomDatabase
import androidx.room.TypeConverter
import androidx.room.TypeConverters
import androidx.room.migration.Migration

class RoomConverters {
    @TypeConverter
    fun fromKind(kind: CaptureKind): String = kind.name

    @TypeConverter
    fun toKind(value: String): CaptureKind = CaptureKind.valueOf(value)

    @TypeConverter
    fun fromState(state: CaptureState): String = state.name

    @TypeConverter
    fun toState(value: String): CaptureState = CaptureState.valueOf(value)
}

@Database(
    entities = [CaptureEntity::class, ChatEntity::class, CaptureExtrasEntity::class],
    version = 1,
    exportSchema = true
)
@TypeConverters(RoomConverters::class)
abstract class AppDatabase : RoomDatabase() {
    abstract fun captureDao(): CaptureDao
    abstract fun chatDao(): ChatDao

    companion object {
        val MIGRATIONS: Array<Migration> = emptyArray()

        @Volatile
        private var instance: AppDatabase? = null

        fun get(context: Context): AppDatabase {
            return instance ?: synchronized(this) {
                instance ?: Room.databaseBuilder(
                    context.applicationContext,
                    AppDatabase::class.java,
                    "viewonce_archive.db"
                )
                    .addMigrations(*MIGRATIONS)
                    .build()
                    .also { instance = it }
            }
        }
    }
}
