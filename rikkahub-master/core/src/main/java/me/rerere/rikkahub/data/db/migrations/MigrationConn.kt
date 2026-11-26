package me.rerere.rikkahub.data.db.migrations

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement

// Windows 移植：Room3 迁移回调收 androidx.sqlite.SQLiteConnection（不再是 SupportSQLiteDatabase），
// 这里提供原 db.execSQL / db.query + Cursor 循环的等价样板。
// 事务无需手写：Room 迁移本身包在一个事务里（原 beginTransaction 样板随之删除）。

internal fun SQLiteConnection.execSQL(sql: String) {
    prepare(sql).use { it.step() }
}

internal fun SQLiteConnection.execSQL(sql: String, vararg args: Any?) {
    prepare(sql).use { stmt ->
        stmt.bindArgs(args)
        stmt.step()
    }
}

internal fun SQLiteStatement.bindArgs(args: Array<out Any?>) {
    args.forEachIndexed { i, arg ->
        val idx = i + 1
        when (arg) {
            null -> bindNull(idx)
            is String -> bindText(idx, arg)
            is Int -> bindLong(idx, arg.toLong())
            is Long -> bindLong(idx, arg)
            is Boolean -> bindLong(idx, if (arg) 1L else 0L)
            is Double -> bindDouble(idx, arg)
            is ByteArray -> bindBlob(idx, arg)
            else -> bindText(idx, arg.toString())
        }
    }
}

/** 等价于原 `db.query(...)` + while(cursor.moveToNext()) 循环，一次收集全部行 */
internal inline fun <T> SQLiteConnection.queryRows(
    sql: String,
    vararg args: Any?,
    mapper: (SQLiteStatement) -> T,
): List<T> {
    prepare(sql).use { stmt ->
        stmt.bindArgs(args)
        val out = mutableListOf<T>()
        while (stmt.step()) {
            out.add(mapper(stmt))
        }
        return out
    }
}
