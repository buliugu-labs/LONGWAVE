# room3-probe — Room3 选型探针（2026-11-26）

独立的最小 Gradle 工程，用于验证 `:core` 抽取的数据库选型结论（结论详情见仓库根
`MIGRATION_PROGRESS(11-26-0009).md` 第四节）：

- `androidx.room3:room3-runtime/compiler:3.0.3` 在**纯 JVM 模块（无 AGP）+ KSP2** 下代码生成成功
- `androidx.sqlite:sqlite-bundled-jvm:2.7.1`（BundledSQLiteDriver）自带 `natives/windows_x64/sqliteJni.dll`，Windows 直接可用
- FTS5 可用；`trigram` 分词器中文子串匹配命中（`unicode61` 不行）→ 消息搜索用它替代 libsimple 的 `simple` 分词

## 运行

```powershell
# 注意：本目录路径必须保持 ASCII（Gradle #30304：中文路径会让测试 worker 类加载失败）
D:\dev\LONGWAVE\terminal\longwave\android\gradlew.bat -p D:\dev\LONGWAVE\terminal\tools\room3-probe test --console=plain
```

## API 笔记（Room3 相对 Room2 的破坏性变化）

- import 全部改为 `androidx.room3.*`
- `Room.databaseBuilder<T>(绝对路径)`（reified，无 Context）+ `.setDriver(BundledSQLiteDriver())`
- `Migration.migrate` / `RoomDatabase.Callback.onOpen` 均为 **suspend**，参数是 `androidx.sqlite.SQLiteConnection`
- 非 DAO 原生 SQL：`db.useWriterConnection { tx -> tx.usePrepared(sql) { stmt -> ... } }`
- 生成的实现类是 `internal X_Impl`，builder 默认反射实例化
