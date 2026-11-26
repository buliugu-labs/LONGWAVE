package probe

import androidx.room3.Dao
import androidx.room3.Database
import androidx.room3.Entity
import androidx.room3.PrimaryKey
import androidx.room3.Room
import androidx.room3.RoomDatabase
import androidx.room3.Upsert
import androidx.room3.Query

@Entity(tableName = "item")
data class Item(
    @PrimaryKey val id: String,
    val text: String,
)

@Dao
interface ItemDao {
    @Upsert
    suspend fun upsert(item: Item)

    @Query("SELECT text FROM item WHERE id = :id")
    suspend fun text(id: String): String?
}

@Database(entities = [Item::class], version = 1, exportSchema = true)
abstract class ProbeDb : RoomDatabase() {
    abstract fun dao(): ItemDao
}

object DbProvider {
    fun create(path: String): ProbeDb =
        Room.databaseBuilder<ProbeDb>(path)
            .setDriver(androidx.sqlite.driver.bundled.BundledSQLiteDriver())
            .setJournalMode(RoomDatabase.JournalMode.WRITE_AHEAD_LOGGING)
            .build()
}
