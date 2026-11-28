# RikkaHub Windows 移植进度日志（A 方案：Ktor 后端 + web-ui + 桌面壳）

> 时间：2026-11-26 00:09 创建；10:50 更新
> 仓库：`D:\dev\rikkahub`（git 根，代码在 `rikkahub-master/`；**已从 `D:\编程\RIKKAHUB移植` 迁移，勿再用旧路径**，旧目录为残留副本可删）
> 决策记录：路线 A；功能范围＝核心聊天 + MCP/Skills/联网搜索 + 文档解析 + 图片解析；
> 同步采用「单一后端」思路，实时同步工具（后端 + 安卓分支）日后在**新项目**做。

## 一、环境与基础

- JDK 21、Node 22、pnpm 12.23（已全局装）；无 Android SDK（一期不构建 Android 模块，无影响）
- git 仓库已初始化（无远端），每阶段一个 commit，可回退
- Gradle 9.6 wrapper 已改走 **腾讯云镜像**（`gradle-wrapper.properties`），仓库加了 **阿里云镜像**（`settings.gradle.kts` 与 `build-logic/settings.gradle.kts`），否则下载超时
- `build.gradle.kts`（根）：spotless 已禁用（依赖不存在的 origin/master 远端）
- `settings.gradle.kts`：只 include 了 ai/search/common/document/web/mediagen/oauth；app、ui、speech、terminal、workspace、material3 注释保留备查

## 二、已完成 ✅

### build-logic
- 新增 `JvmLibraryConventionPlugin.kt`（插件 id `rikkahub.jvm.library`）：kotlin("jvm") + Java/Kotlin 目标均锁 17（已修复 JVM target 21/17 不一致问题）+ 注册到 `build-logic/build.gradle.kts`
- `gradle/libs.versions.toml` 新增：`quickjs-jvm`、`slf4j-simple`、`imageio-webp`(3.12.0)

### common 模块 → JVM
- `build.gradle.kts` 转 `rikkahub.jvm.library`；删 floatingx/core-ktx/androidTest/Manifest/ExampleUnitTest
- 删 `common/android/ContextUtil.kt`（仅 app/speech 用）
- `AcceptLang.kt`：删 `fromAndroid`/`systemLocalesAndroid`（JVM 用 `fromJvmSystem()`）
- `Logging.kt` 是纯代码，保留（包名仍叫 `me.rerere.common.android`，无害）

### document / mediagen → JVM（零代码改动）
- 仅换插件、删 Manifest/androidTest/core-ktx。自研 PDF 解析器和 6 家生图厂商适配器直接可编译

### web 模块 → JVM
- 转插件、删 Manifest；Ktor CIO 纯 JVM 可直接用
- `buildWebUi`（pnpm 构建 web-ui → `web/src/main/resources/static`）保留但**不再挂 preBuild**，出包时显式跑 `:web:buildWebUi`

### oauth 模块 → JVM
- 删 `OAuthCallbackForegroundService.kt`、Manifest、res/
- `OAuthLoopbackCallbackServer.kt`：剥离 Context/StringRes/前台服务保活；HTML 页用英文兜底文案；`languageTag` 改 `Locale.getDefault()`
- `OAuthAuthorizationLauncher.kt`：重写为 `SystemBrowserOAuthAuthorizationLauncher`（ProcessBuilder 开系统浏览器）

### ai 模块 → JVM
- 新增 `ai/util/Log.kt`（internal slf4j 门面，签名同 android.util.Log，28 处调用点零改动）
- 新增 `ai/util/RequestLog.kt` 重写：`BuildConfig.DEBUG` → `-Drikkahub.debug=true` 系统属性
- `KeyRoulette`：`lru(Context)` → `lru(cacheDir: File)`；`LruKeyRoulette` 改持 File
- `ProviderManager`/`OpenAI|Google|ClaudeProvider`：构造参数 `context: Context?` → `cacheDir: File?`
- `ProviderSetting.kt`：删除 `@Composable description/shortDescription`（纯 UI 字段，全链路 5 处）
- `FileEncoder.kt` 重写：Bitmap/ExifInterface → ImageIO + java.awt（双线性渐进缩放、EXIF 8 种摆正、JPEG 质量参数、webp 解码靠 `imageio-webp` runtime 依赖、HEIC 仍然解码失败=与上游行为一致）
- `build.gradle.kts` 加 `metadata-extractor`、`imageio-webp`、删 compose/core-ktx/buildConfig

### search 模块 → JVM
- 脚本批量剥离 21 个文件的 `@Composable fun Description() {...}` 块与 android/androidx import
- ⚠️ 脚本曾把 `SearchService.kt` 接口的 companion object **误删**（regex 吞到接口闭合括号），已手工重建（search/scrape 声明 + getService + init(client, cacheDir: File?) + httpClient/keyRoulette/json）——**必须 diff 复核**
- 新增 `search/Log.kt` slf4j 门面（Grok/LinkUp/Perplexity/RikkaHub/SearXNG 5 处 Log 调用）
- build 转 JVM 插件，quickjs 用 `-jvm` 变体

## 三、已完成 ✅（一期模块全绿）

- 2026-11-26 上午：`gradlew :common:test :document:build :mediagen:build :oauth:test :ai:build :search:test :web:classes` **BUILD SUCCESSFUL**
  - common/oauth/search/ai 全部单测 0 失败（合计 ~360 用例，含 `FileEncoderExifTransformTest` 6 例、ChatGPT/Claude/Google/OpenAI provider 请求构造测试等）
  - 本轮修掉的编译错误：ai 两处 `import java.io.File` 重复（Conflicting import）；`FileEncoder.kt` 用对 `javax.imageio.IIOImage`（此前误写 ImageIOImage），JPEG writer 不再 setMode（`JPEGImageWriteParam` 默认即 MODE_EXPLICIT，且 JVM 下 `ImageWriteParam` 无 getMode 配对，Kotlin 合成属性不可用）；document 加 `xmlpull:xmlpull:1.1.3.1` + `kxml2:kxml2:2.3.0`（Android framework 内置 org.xmlpull，JVM 需显式加）；search `SearchService.kt` 手工重建部分补回 `import java.io.File`

## 三之一、踩坑记录：中文路径导致 Gradle 测试 worker 必挂 🚩

- 症状：`:common:test` 报 `Could not execute test class` → 真因 `ClassNotFoundException`，但 class 明明在 `build/classes/kotlin/test`、目录也在 test classpath 上。
- 根因：**Gradle bug [#30304](https://github.com/gradle/gradle/issues/30304)**。Gradle 把 worker 的 classpath 以 **UTF-8** 写进 `@argfile`（`gradle-worker-classpath*.txt`），而 JDK Windows 原生启动器按 **系统 ANSI 代码页(GBK)** 解析 argfile → 含中文的路径条目乱码 → worker 类加载器找不到类。与配置缓存/JUnit 版本/测试框架选择均无关（已用最小 Java 复现工程证实：UTF-8 argfile 挂，GBK argfile 正常）。
- 已验证无效的方案：`subst F:`（Gradle canonicalize 会把虚拟盘符解析回真实中文路径）；`-Dfile.encoding=UTF-8`（JDK 读 argfile 不吃此参数，属 by-design）。
- **最终解法：整个仓库物理迁移到 ASCII 路径 `D:\dev\rikkahub`**（robocopy 镜像 + git log/status 验证完整）。今后凡 fork JVM 子进程传 classpath/路径的场景都受此坑约束，**保持 ASCII 路径**。

## 三之二、遗留 ⚠️

- `search/SearchService.kt` companion object 是手工重建的，编译+测试已绿，仍建议与上游 diff 复核语义。

## 四、下一步（按优先级）

1. **修编译错误** ✅ 已全部完成（见第三节）；下一步直接从 :core 抽取开始
2. **抽 `:core` 模块（移植主战场）**，把 app 的数据层搬进来（参考子任务分析结论，70% 可直接复制）：
   - 新建 `core/` + `rikkahub.jvm.library`，从 `app/src/main/java/me/rerere/rikkahub/` 复制：`data/db`(实体+DAO+migrations)、`data/model`、`data/datastore`、`service/ChatService.kt`+`ConversationSession*`、`data/ai/`(transformers+mcp+tools 大部分)、`data/sync`(BackupManager+WebDAV/S3)、`data/remote`、`utils` 纯文件
   - 三个关键抽象（分析报告估 15-20 个抽象点，先做这三个）：
     a) `StringsProvider`：ChatService 34 处 + 数据层共 ~80 处 `context.getString(R.string.*)` → 接口或先直接塞英文字面量
     b) `Paths { dataDir, cacheDir, filesDir }`：替换 ~25 处 Context 注入
     c) `FileStore`：`FilesManager`(29 处 Uri)/`FileUtils`/`Conversation.files: List<Uri>`→String，Windows 实现=java.io.File
    - **Room 选型已定（11-26 探针验证）**：**Room3（androidx.room3:room3-runtime:3.0.3 + room3-compiler:3.0.3 KSP）+ androidx.sqlite:sqlite-bundled-jvm:2.7.1（BundledSQLiteDriver）**。
      - 探针实测（temp/room3-probe）：纯 JVM 无 AGP 下 KSP2 代码生成 OK；bundled 驱动自带 natives/windows_x64/sqliteJni.dll；FTS5 可用；**trigram 分词器中文子串匹配直接命中**（unicode61 不行）→ 消息搜索用 tokenize='trigram' 替代 libsimple 的 simple，simple_query()/simple_snippet() 换原生 MATCH 语法 + snippet()（2 字以内短查询 trigram 退化处理，MessageFtsManager 适配）。
      - Room3 破坏性变更（移植必处理）：① import 全换 androidx.room3.*（app 数据层 121 处，机械替换）；② Room.databaseBuilder<T>(绝对路径)（reified、无 Context）+ setDriver()；③ Migration.migrate/Callback.onOpen suspend 化且收 androidx.sqlite.SQLiteConnection（不再是 SupportSQLiteDatabase），8 个手写迁移 + 4 个 AutoMigrationSpec + MessageFtsManager 回调改调用样板（SQL 不变）；④ 非 DAO 原生 SQL 用 db.useWriterConnection { tx.usePrepared(sql){...} }；⑤ 生成类 internal X_Impl 由 builder 反射实例化。
      - DAO（12 个）/实体（14 个）注解与 suspend/Flow 风格预计原样可用；PagingSource 需确认 room3-paging jvm 变体 + androidx.paging KMP，撞上了再议（可先降 Flow<List>）。
      - 淘汰项：requery sqlite-android（jitpack fork）、libsimple .so、SQLiteConfiguration.openHelperFactory 整套删除。
   - `Conversation.files` 一行改 `List<String>`；`AppDatabaseFactory`/`SQLiteConfiguration` 重做

### 四之二、:core 第一批落地（11-26，编译+冒烟测试已绿）✅

已建 `:core`（`rikkahub.jvm.library` + serialization + ksp，catalog 加 `room3=3.0.3`/`sqlite-bundled=2.7.1`），搬入并适配：14 实体 + 12 DAO + AppDatabase(v34) + 25 AutoMigration(含 4 spec) + 8 手写 Migration + DatabaseMigrationTracker + utils/Json + utils/Log(internal 简版 shim)；`core/schemas` junction 指向 `app/schemas`（保留 34 个上游 schema 做回归）。

- **Room3 落地新发现（补充「四、2」清单）**：
  ⑥ `@TypeConverter/@TypeConverters` 已删除 → `@ColumnTypeConverter/@ColumnTypeConverters`（方法名随意、object 直接注册；带构造参数才用 `@ProvidedColumnTypeConverter` + `addColumnTypeConverter(instance)`）。这是 AppDatabase 报 `MissingType` 的根因。
  ⑦ `SQLiteConnection` 无事务 API：Room 自动把迁移包进事务，原 beginTransaction 样板全部删除（`migrations/MigrationConn.kt` 提供 `execSQL/queryRows` 等价样板）。
  ⑧ `room3-paging` **无 JVM 变体** → 一期删 DAO 的 4 个 PagingSource 方法：ConversationDAO 分页由 WebApi 层 LIMIT/OFFSET 替代；MediaCreationDAO.nodePagingSource→`getNodes(sessionId,limit,offset)`；TranslationHistoryDAO.pagingAll→`getAll()`；GenMediaDAO 用已有 suspend 全量。
  ⑨ `androidx.sqlite.db.SupportSQLiteDatabase` 在 sqlite **jvm** 变体不存在，迁移签名固定 `suspend fun migrate(db: androidx.sqlite.SQLiteConnection)`（`AutoMigrationSpec.onPostMigrate` 同）。
  ⑩ 迁移对 app 层模型的依赖最小内联：`Migration_6_7` 用等价 `LegacyMessageNode`（JSON 字段名/顺序一致）；`Migration_27_28` 内联 `PROFILE_PATH="/profile.md"`；`Migration_11_12` 去掉 Android 特有 `SQLiteBlobTooBigException` cursor 窗口分支。`WorkspaceEntity` 删 `me.rerere.workspace.*` helper（字段全字符串，语义不变），`SshWorkspaceSettings/SshHostKey/SshAuthType` 暂内联到 core（workspace 迁移后回接）。
- **schema 兼容性实证**：Room3 KSP 重跑后 `app/schemas/.../34.json` **未改写**（同内容跳过导出）→ Room3 schema 与 Room 2.8.5 逐字节一致；impl identity `4c94f9b43fb6614c97afcc5e53648650`。
- **`:core:test` 冒烟绿**（`AppDatabaseSmokeTest`）：`Room.databaseBuilder<AppDatabase>(path).setDriver(BundledSQLiteDriver()).setJournalMode(WAL)` 建库、DAO insert + Flow 查询（含中文）、FTS5 trigram 中文子串 MATCH，Windows JVM 全过。
- 未动：`AppDatabaseFactory`/`SQLiteConfiguration`（等 `Paths` 抽象）、MessageFtsManager、data/model 其余、datastore。

### 四之三、:core 第二批落地（11-26 续，Paths + 工厂 + FTS trigram）✅

- `data/paths/AppPaths.kt`：`AppPaths { dataDir/cacheDir/filesDir }` 接口 + `DesktopAppPaths(rootDir)` + `defaultAppRootDir()`（%APPDATA%/RikkaHub，回落 ~/.rikkahub）。桌面壳注入，core 不感知平台。
- `AppDatabaseFactory.create(paths, name)`（public）：`Room.databaseBuilder<AppDatabase>(File(dataDir, "rikka_hub").absolutePath).setDriver(BundledSQLiteDriver())` + WAL + 8 手写迁移 + onOpen 回调（suspend，删 simple_dict 残留 + 建 FTS 表）。core 版 `SQLiteConfiguration` 只剩库名常量（requery/libsimple 整套已删）。
- `MessageFtsManager` trigram 重写（core 版与上游语义差异点）：
  - `indexConversation(Conversation)` → `indexMessages(conversationId, List<FtsIndexedMessage>)`：core 无 data.model，DTO 解耦，调用方（repository 层后续）负责映射；`ftsTextOf(UIMessage)` 保留提取逻辑。
  - 查询构建 `buildFtsQuery(keyword) → FtsQuery(match, likeTerms)`：≥3 codepoint 片段拼成 trigram MATCH 字面量（AND 连接，"" 转义）；1-2 字片段退化为 LIKE（无 MATCH 时 snippet() 换 substr、ORDER BY 去掉 rank）。替代上游 simple_query/NEAR 方案。
  - 测试：`FtsQueryTest`（5 例）+ `MessageFtsManagerTest` 集成（建库→索引两会话→中文子串/snippet 高亮/2 字 LIKE/ASCII 大小写不敏感/助手过滤/增量更新与删除/删会话/deleteAll），`:core:test` 全绿。
- ⚠️ 备份导入注意：Android 备份 .db 的 message_fts 用 `simple` 分词器建，JVM 打开即报 "no such tokenizer"，导入流程必须先 DROP message_fts(+message_fts_rowid) 重建再全量索引。

### 四之四、:core 第三批：data/model 主体（11-26 续，编译+测试绿）✅

- 搬入 16 个文件：`data/model` 全家（Conversation/MessageNode、Assistant、ConversationConfig、ConversationFork、ConversationMessages、Favorite、MediaCreation、MemoryFile、GenerationPhase、Avatar/Folder/Tag/Leaderboard/Sponsor 等）+ `utils/CacheUtil.kt`(SimpleCache) + `data/ai/tools/local/LocalToolOption.kt` + `data/skills/SkillFrontmatterParser.kt`（core 加 snakeyaml 依赖）。
- 三处 JVM 化修改：
  - `Conversation.files`：`List<Uri>` → `List<String>`（file:// URL 直接排序返回），删 android.net.Uri/toUri。
  - `Conversation.fillModelSnapshots(Settings)` → `(models: Map<Uuid, Model>)`，调用方从 Settings 里取 models。
  - `DEFAULT_ASSISTANT_ID` 在 Conversation.kt 内联（值=DB 列默认 assistant_id），datastore 迁入后统一。
  - `ConversationConfig.kt` 暂删 5 个 Settings 扩展（withAssistantUpdate/getStoredAssistantOf/getAssistantOf/getChatModelOf/bindConfig），文件尾有 TODO 标注，随 datastore 批次回迁。
- 测试：`ModelSerializationTest`（MessageNode 分支/Conversation 含 Document 附件往返+files 字符串化/Assistant 往返/MemoryFile.PROFILE_PATH 与 Migration_27_28 常量一致性）；`:core:test` 及全模块回归（common/oauth/search/ai/core 测试 + document/mediagen 构建 + web classes）BUILD SUCCESSFUL。

### 四之五、:core 第四批：datastore/Settings 体系（11-26 续，编译+测试绿）✅

- 搬入 25 个文件：`data/datastore` 8 个（Settings/SettingsFields/SettingsExt/SettingsNormalization/DefaultSettings/DefaultProviders/RecommendedProviders/PreferencesStore）+ `datastore/migration` 6 个（V1–V5 DataMigration + SettingsJsonMigrator，本就 JVM 干净）+ `data/ai/prompts` 7 个 + `data/ai/mcp/McpConfig.kt`(McpServerConfig，只依赖 ai InputSchema) + `data/sync/s3/S3Config.kt` + `ui/theme/CustomTheme.kt`(瘦身版) + speech 模块的 `TTSProviderSetting.kt`/`ASRProviderSetting.kt`（纯 @Serializable 类型，speech 模块本体仍不出货）。
- ⚠️ 快照不一致发现：app 层的 DefaultProviders/RecommendedProviders/SettingsNormalization 引用 `ProviderSetting.description/shortDescription`（Compose 展示元数据），但本快照 ai 模块的 ProviderSetting 没有这些字段（app 模块被注释出构建，此不一致从未暴露）。core 移植时剥掉这些多行 `description = { }` 实参与 Compose 辅助函数，recommended 分支只剩 builtIn 同步；不影响持久化 JSON。
- JVM 化细节：`PreferencesStore`：Context→`AppPaths`（磁盘文件保持 Android 同名 `settings.preferences_pb`）、`AppScope`→`CoroutineScope` 注入、Log→core shim；`Settings.themeId` 默认值内联 `DEFAULT_THEME_ID = "sakura"`（= PresetThemes[0].id）；CustomTheme 只留序列化字段（generateColorScheme 留 app 侧）；MemoryPrompts 的 `NEW_FILE_VERSION` 常量内联；Conversation.kt 的内联 DEFAULT_ASSISTANT_ID 改回 import datastore 版。
- ✅ 待验证点 2 关闭：androidx.datastore-preferences 1.3.0 的 JVM 变体在 Windows 路径下编译+读写测试通过。
- 测试：`SettingsStoreTest`（空盘首读归一化补齐内置提供商/助手/TTS → update/selectAssistant 落盘 → 无效助手 ID 被 withoutInvalidReferences 回退 → largeStoredFieldsFlow 大字段视图）；`:core:test` 12 例全绿，全模块回归 BUILD SUCCESSFUL。

### 四之六、:core 第五批：repository 层主体（11-26 续，编译+测试绿）✅

- 搬入 9 个 repository + `data/files/FilesManager.kt`、`FileUtils.kt` 的 JVM 版：Favorite(+Adapter/NodeFavoriteAdapter)、Files、Folder、Memory、GenMedia、TranslationHistory、Conversation（核心）。
- Paging 落地方案：ConversationDAO 补 4 个 `LIMIT :limit OFFSET :offset` 的 suspend 分页查询（原 6 个 PagingSource 方法换掉），`ConversationPageResult(items, nextOffset)` 语义兼容原 nextKey 翻页；GenMedia/TranslationHistory 改 suspend 全量。Flow<PagingData> 系方法整体不迁（Android UI 专属）。
- `FilesManager` JVM 化：Context/AppScope→`AppPaths`/CoroutineScope；`android.net.Uri` 参数全换 URL 字符串（file:///、本地路径、http(s) 可远程拉取复制）；contentResolver 复制→本地流；Base64 图不再 Bitmap 重压缩（原字节按声明格式落盘）；`FileUtils` 的 MimeTypeMap→内置扩展名表（嗅探逻辑保留）；SAF（DocumentsContract）/相册导出（saveMessageImage）删除。
  - ⚠️ 坑：JDK 某些路径 `File.toURI()` 产出 `file:/D:/` 单斜杠形式，与 `localFileUrls()` 的 `file://` 前缀判断不兼容 → 统一走 `FileUtils.toFileUrl()` 补齐为 `file:///`。
- ConversationRepository 其他改造：`withTransaction`→Room3 `withWriteTransaction(database)`（本批发现 Room3 有顶层 `withWriteTransaction`/`withReadTransaction` 扩展）；FTS 索引经 `ftsMessagesOf()` 映射（messageId=UIMessage.id，同上游）；SQLiteBlobTooBigException catch 删除（JVM 无此异常），IllegalStateException 跳坏节点兜底保留。
- `MemoryPrompts` 的 NEW_FILE_VERSION 回归 MemoryRepository 伴生对象定义。
- 未搬（后续批次）：MediaCreationRepository（Context+FileFolders+Bitmap 文件层，随 mediagen 接线做）、WorkspaceRepository（542 行，深度依赖 workspace 模块的 SSH/PRoot 后端，二期 WSL2 改造时一起做）。
- 测试：`ConversationRepositoryTest` 端到端（DB+FTS+FilesManager 全链路：含附件 Document 的会话插入/读回/分支 selectIndex、FTS 中文搜索随保存生效、update 后旧内容出索引、hasFileReference、LIMIT/OFFSET 翻页 nextOffset 链、标题搜索分页、删除会话连带文件+登记记录+FTS 清理）。`:core:test` 13 例全绿，全模块回归 BUILD SUCCESSFUL。

### 四之七、:core 第六批：生成流程地基（session/转换器/技能）（11-26 续，编译+测试绿）✅

- `service/ConversationSession.kt`、`ConversationSessionManager.kt`、`ConversationInbox.kt` 搬入（只换 Log 与包名）：会话内存态唯一权威（update/flush/updateDraft/updateMetadata/replace + incarnation）、引用计数与空闲回收、收件箱（排队/编辑/通知/暂停）。
- `data/ai/transformers` 全套 10 个（`WorkspaceReminderTransformer` 随 workspace 二期）：
  - `TransformerContext` 的 `android.content.Context` → `AppPaths`；靠 Koin 的 object 改构造注入 class（Ocr/Base64Image/Placeholder）。
  - Placeholder：`@Composable` 显示名 → 纯字符串；`battery_level` 删除（JVM 无标准 API），`system_version`/`device_info` 换成 os.name/version/arch。OCR 缓存文件落 `paths.cacheDir/ocr_cache.json`。
  - DocumentAsPrompt：`uri.toUri().toFile()` → `FileUtils.urlToFile()`（用 `URI.path` 才能解 %20）；`path="..."` 属性只对真实存在的文件给出。
- `data/skills` 全套：内置技能从 APK assets 改为 **classpath 资源 `builtin_skills/`**（exploded classes 与 jar 两种形态都支持），版本戳由 packageManager.lastUpdateTime 改为资源根 URL；`skill-creator/SKILL.md` 已复制进 `core/src/main/resources`。
- `data/ai`：UsageRecorder（provider 包一层记 usage）、TranslationHandler、ConversationMetaGenerator、AIRequestInterceptor、RequestLoggingInterceptor；`backgroundTextGenerationParams`/`Settings.retryPolicy` 拆到 `BackgroundRequests.kt`（避免依赖 ChatRequestFactory）。
- `utils/StringUtils.kt`(commons-text)、`utils/TimeUtil.kt`、`data/event/AppEvent(+Bus)` 搬入；core 新增依赖 pebble、commons-text、`:common`、`:document`。
- ⚠️ **修掉一个真 bug**：`PreferencesStore` 里 `settingsDataStore` 是全局单变量（Android 进程只有一份设置文件所以没暴露），JVM 多 AppPaths 场景下第二个 store 会读到第一个 store 的文件——新增测试后 `SettingsStoreTest` 直接被污染成读别人的 assistantId。改为按设置文件绝对路径 `ConcurrentHashMap` 缓存。
- ✅ **待验证点 6 有结论**：MCP SDK fork `com.github.rikkahub.mcp-kotlin-sdk:kotlin-sdk-client:0.15.0-rikka.4` 的 Gradle module metadata 里有 `jvmApiElements-published`/`jvmRuntimeElements-published`（platformType=jvm、standard-jvm）→ **JVM 产物可用，McpManager 可以移植**。
- 测试：`:core:test` 30 例全绿（新增 17 例）：会话内存态/落库语义/收件箱 6 例，转换器管线 8 例（占位符、时间提醒、提示注入、think 标签、正则、Pebble 模板、附件转文本、base64 落盘），技能层 3 例（内置技能解包、无效目录清理、路径穿越与校验器）。全模块回归 BUILD SUCCESSFUL。

### 四之七之二、:core 第七批：MCP 运行时（11-27，编译+测试绿）✅

- `data/ai/mcp` 全套 6 文件搬入：`McpManager`(公共入口)/`McpSessionRegistry`(每 server 一台连接状态机：Mutex 串行 connect/sync/close + 指数退避重连)/`McpStatus`/`McpToolSchema`(SDK inputSchema → `InputSchema.Obj`，`$ref` 文档内联展开)/`McpOAuthCoordinator`(PKCE+动态注册+CIMD+loopback 回调)/`McpOAuthDiscoveryClient`(RFC 9728/8414 元数据发现)。
- JVM 化要点：
  - `AppScope` → 注入 `CoroutineScope`；`SettingsStore` 用 core 自己的类（不再区分接口/实现）。
  - OAuth 授权页：`CustomTabsOAuthAuthorizationLauncher` → **`SystemBrowserOAuthAuthorizationLauncher`**（oauth 模块已有，`cmd /c start` 打开默认浏览器）；`OAuthLoopbackCallbackServer.openSession()` 的 Context 参数已在 Phase 1 JVM 化时去掉。`Dispatchers.Main` 切线程删掉（headless JVM 没有 Main）。
  - `android.webkit.MimeTypeMap` → `extensionForMimeType()`（MIME subtype 通常即扩展名）。图片内容仍经 `FilesManager.saveUploadFromBytes` 落盘，URL 用 `FileUtils.toFileUrl`。
- **依赖新增**：`:oauth`、`libs.modelcontextprotocol.kotlin.sdk`（api，`Client` 出现在公共签名）、ktor client core/okhttp/content-negotiation/serialization-json。确认 SDK 的 jvm 变体（standard-jvm）实际可解析可编译。
- 测试 3 例（`:core:test` 33 例全绿）：`connectionKey` 语义（工具开关不触发重连、URL/名称/Bearer token 触发）、ToolSchema `$defs`/`$ref` 内联（同级关键字覆盖被引用定义）、McpManager 空配置冒烟。
- 坑：triple-quote 里的 `\$ref` 经写盘工具后变成 `$ref` 触发字符串插值——测试里的 JSON 改用 `@` 占位再 `replace("@", "$")` 绕开。

### 四之七之三、:core 第八批：工具层 data/ai/tools（11-27，编译+测试绿）✅

- 原样搬入（零改动，全无 Android 依赖）：`MemoryTools`(6 个记忆读写工具+版本冲突)/`MemoryContentGuard`(身份证/SSN/银行卡 Luhn 写前拦截)/`ConversationTools`(recent_chats/conversation_search/conversation_read)/`SearchTools`(search_web/scrape_web，接 `:search`)/`SkillsTools`(use_skill)/`TextReplacers`(exact/line_trimmed/block_anchor 三级替换，先搬入随 workspace 二期接线)/`local/` 的 AskUser、TimeInfo、ChartDisplay、Javascript(QuickJS)。
- **剔除**（Android 专属，二期再说或不进桌面）：`WorkspaceTools`(475)、`CalendarTool`(438)、`PhoneUseTool`(420)、`ScreenTimeTool`(274)、`TextToSpeechTool`(55)。`LocalToolOption` 枚举值保留（兼容已持久化设置 JSON），`LocalTools` 注册表只装 5 个桌面可用工具、构造参数清零。
- `ClipboardTool`：`Context.readClipboardText` → core 新增 `utils/Clipboard.kt`（AWT `Toolkit.systemClipboard`，headless 下读返回空串/写仅记日志；桌面壳有 GUI 时正常）。
- `ChatToolFactory`：去掉 `Context/WorkspaceRepository/BackgroundShellManager` 三个构造参数；`withOutputTruncation`（超长工具输出落 `/tool_outputs` 给 shell 读）依赖工作区，随二期恢复。保留 `shouldUseExternalWebSearch` 与 `InvalidMcpServerNamesException`。
- **依赖新增**：`libs.quickjs.jvm`。**待验证点 4 结案**：`io.github.dokar3:quickjs-kt-jvm:1.0.15` 在 Maven Central 存在（最新 1.0.18），且 **Windows x64 原生库实测可用**（求值+console 捕获+死循环 1s 超时中断全过）。
- 测试 5 例（`:core:test` 38 例全绿）：guard 三类敏感号与误伤检查、replaceText 三级降级与多匹配报错、QuickJS 执行/超时、记忆库读写冲突全流程、ChatToolFactory 组装（memory 6 + local 3 + conversation 2 名单精确匹配）。
- 坑：测试里 2 空格缩进的 oldText 恰好是 4 空格缩进内容的**子串**，exact 级先命中——line_trimmed 用例必须构造非子串关系。

### 四之七之四、:core 第九批：ChatRequestFactory + MemoryConsolidator（11-27，编译+测试绿）✅

- `ChatRequestFactory`：`Context → AppPaths`；`R` 字符串（压缩摘要报错文案）内联；`WorkspaceReminderTransformer` 随 workspace 二期加回。`Ocr/Placeholder/Base64Image/Template` 四个原来靠 Koin 的 transformer 改为构造注入。`ChatTurnContext`/`AgentHooks` 组装、压缩摘要（withRetry + 独立协程取消）原样保留。
- **补齐** `data/model/ConversationConfig.kt`：批次三时留桩的 `withAssistantUpdate / getStoredAssistantOf / getAssistantOf / getChatModelOf / bindConfig` 五个函数迁入（依赖的 `findModelById/getAssistantById/getCurrentAssistant` 在 core `SettingsExt`）。
- `MemoryConsolidator`：**零改动**照搬（409 行全无 Android 依赖，`Logging` 在 common JVM 版已有）。
- 测试 8 例（`:core:test` 46 例全绿）：continuation hint 三种位置、compressionSummary 剥 think 标签/拒绝工具调用、createContext 全接线冒烟（SettingsStore+db+MCP+skills 组装出 `get_time_info`）、initialMemoryProgress 回看 12 轮、pendingMemoryTurns 未完成尾轮扣留/14 轮批次截断进度停在第 13 轮前/检查点与纯图片轮不成轮、collectPending 先确认再截断。
- 坑：DataStore 序列化往返后 Settings 里的 provider **不是同一实例**，断言只能 `assertEquals` 不能 `assertSame`。

### 四之七之五、:core 第十批：ChatService 生成主流程（11-27，编译+测试绿）✅

- `service/ChatService.kt`(1535 行) 迁入 core。**删的**：`Application/AppScope` → 注入 `CoroutineScope`；`ChatGenerationForegroundService` 保活 acquire/release（`launchGenerationJob` 直接跑协程，`keepAliveInBackground` 参数连调用点一起删）；`BackgroundShellManager`（noticeEvents 的 init 收集、删会话时 killConversation）随 workspace 二期再加回。
- **R 字符串** → 新增 `service/ChatServiceStrings.kt`（29 个 en 原文，含 `%1$s` 格式串用 `String.format`）。`reportFailure(title: Int@StringRes)` → `title: String`。
- `androidx.core.net.toUri` 全拆——core 的 `FilesManager`/`localFileUrls()` 本来就是 URL 字符串层，直接 `List<String>` 进 `deleteChatFiles`。
- **`web/Exceptions.kt`（ApiException 族）迁入 core**（包名不变 `me.rerere.rikkahub.web`，依赖 ktor-http 已在 classpath）：ChatService 抛 BadRequest/NotFound 给 WebApi 层映射 HTTP 状态。
- 适配点：`fillModelSnapshots` core 版收 `Map<Uuid,Model>`（批次三解耦），调用方自己从 settings.providers 拼 map。
- 测试 +1 例（`:core:test` 47 例全绿）：**端到端冒烟**——注册 fake OpenAI Provider（流式 3 个 chunk），`sendMessage` 走完 runAgent → 收件箱 → 落库，验证内存与库里都是 user+assistant 两个节点、流式合并文本 `echo: hello world`、任务槽清空。
- 坑：① `TemplateTransformer` 的 PebbleEngine 必须挂 `AssistantTemplateLoader`（助手 ID 当模板名），裸 `PebbleEngine.Builder().build()` 会在 prepareStep 炸 LoaderException——app 里是 Koin 组装的，DI 还没抽所以测试里手动拼。② ChatService 吞掉生成异常只进 `errors` StateFlow，测试失败要先把它抖出来才看得到真因。③ 测试收尾顺序：`getConversation` 会在 session 已回收时回落 DB，必须在 `db.close()` 之前。

### 四之七之六、WebApi 路由层迁入 :web（11-27，编译+测试绿）✅

- app `web/` 整层搬到 `:web`（包名不变）：`WebApiModule.kt`(configureWebApi)、`WebJwt.kt`(HS256 自研 JWT)、`dto/WebDto.kt`(383 行 DTO+toDto)、routes 全套（Conversation 含 SSE stream/收件箱动作、Events 多路 SSE、Settings、Folder、Files+assets、AIIcon、RouteUtils、ConversationDiff）。
- **`:web` 改为 `api(project(":core"))`** 并补 ktor-serialization-kotlinx-json、serialization 插件、Uuid/Time opt-in；toml 加 `ktor-server-test-host`。
- **Android 触点拆法**：`configureWebApi(context,...)` → `(chatService, conversationRepo, folderRepo, settingsStore, filesManager, filesDir: File, assetsDir: File? = null)`；`/api/files/path` 根目录 = AppPaths.filesDir；上传 DTO 的 url `toUri()` → core `FileUtils.toFileUrl()`（file:// 前缀，Conversation.localFileUrls 认得）。
- **ai-icon 从 assets 改 classpath**：`app/src/main/assets/icons`(57 个 svg/png, 289KB) 拷进 `web/src/main/resources/icons/`，路由走 `getResourceAsStream("/icons/...")`，未命中回落首字母 SVG。`AIIconMatcher.kt`（纯正则）拷进 `:web` 的 `me.rerere.rikkahub.utils`。
- `WebServerManager` JVM 版：去 `Context`/`NsdServiceRegistrar`（Android mDNS+MulticastLock，桌面一期本机 WebView2 不需要，二期要局域网再上 JmDNS）；`AppScope` → 注入 `CoroutineScope`。`DEFAULT_SERVICE_NAME` 常量挪进来。
- core `utils/Log` 从 internal 改 public（`:web` 要用；注释重写时差点被 PS5 编码搞坏——Get-Content/Set-Content 不带 -Encoding UTF8 会按 GBK 读写，**改写含中文的 Kotlin 文件一律用 write 工具或 .NET UTF8Encoding(false)**）。
- 测试 `:web:test` 6 例绿：WebJwt 四例（round-trip/错密钥/过期/垃圾串）+ ai-icon 两例（testApplication：已知品牌命中 classpath 图标、未知品牌回落）。
- 坑：`call.respondOutputStream { input.copyTo(this) }` 包在 `input.use{}`+`runCatching` 里，在 testApplication 下写出**空 body**（200+头齐全但零字节）。改成资源 `readBytes()` 后 `respondBytes(bytes, contentType)` 即稳。
- 至此 **app 侧对话主链路（数据层+服务层+Web API）全部可在 JVM 编译**；剩：`:desktop` 桌面壳（main 入口组装 ChatService/仓库 + WebServerManager + WebView2 + 托盘 + jpackage）、web-ui 构建挂 `:web:buildWebUi`。

### 四之七之七、:desktop 桌面壳（11-27，编译+测试绿+exe 真跑通）✅

- 新模块 `:desktop`（`application` 插件，mainClass `me.rerere.rikkahub.desktop.MainKt`），依赖 `:web`（api 带 `:core`）+ `libs.pebble`（core 是 implementation 不传递）。
- `DesktopApp.kt`：**手写装配替代 Koin**（照 ChatServiceTest 接线：db/SettingsStore/FilesManager/UsageRecorder/仓库/ProviderManager/ChatRequestFactory+4 transformer/MCP/skills/MemoryConsolidation/ChatService/WebServerManager），`AccountCredentialProvider` 一期抛错（chatgpt/grok 账号登录型要搬 app 的 ProviderAccountManager，二期再说）。
- `Main.kt`：参数 `--data-dir/--port/--plain-browser`；根目录 `%APPDATA%\RikkaHub`（core 的 `defaultAppRootDir()` 已有）；端口从 8080 起扫 50 个；`WebServerManager(localhostOnly=true)` 只绑 127.0.0.1，异步 start 轮询 state 到 running；**Edge `--app=` 模式**当窗口（等效 WebView2 独立窗口，`--user-data-dir=<root>/edge-profile` 顺带天然单实例），找不到 msedge 回落默认浏览器；**AWT SystemTray** 托盘（打开/退出菜单+双击回窗口，图标为代码画的 R 圆角方块）。
- 打包：`jlinkRuntime`（最小 runtime：java.base/desktop/naming/management/sql/logging/net.http/jdk.unsupported/jdk.crypto.ec）+ `jpackageImage`（`--type app-image` 免 WiX，产物 `desktop/build/jpackage/image/RikkaHub/RikkaHub.exe`），已 `dependsOn(":web:buildWebUi")`。
- **真验证**：pnpm web-ui 构建成功 → 静态文件进 `web/src/main/resources/static` → 重打包 → 双击 exe 起进程 → `GET /`=200 index.html、`GET /api/ai-icon?name=OpenAI`=200 svg；测后按 profile 精确杀 Edge 窗口 + RikkaHub 进程。
- 测试 `:desktop:test` 1 例绿：DesktopWiringTest（临时目录全接线 + 随机端口起服 + 两个 HTTP 探活 + stop/shutdown 干净退出，headless 不碰托盘）。
- 坑：① `Thread(runnable, name)` 别把 `ActionListener` 当 Runnable 传（编译报 no candidates）。② Exec 任务与 configuration cache 相性差（doFirst 闭包捕获引发 "cannot serialize Gradle script object"）→ `notCompatibleWithConfigurationCache` + 路径在配置期算成纯 File，跑时加 `--no-configuration-cache`。③ 托盘/Edge 窗口在无头 CI 跑不了，所以冒烟测试只测起服链路。
- **桌面版端到端链路到此全通**。下一步建议：在真实 exe 里过一遍 web-ui 主流程发现功能缺口（提供商/助手 CRUD、Mermaid 渲染、附件上传预览），再补 MediaCreationRepository、ProviderAccountManager、备份导入（记得 FTS `simple`→`trigram` 重建）。

### 四之七之八、真机验证 + 设置页（提供商/助手/默认模型）（11-27，编译+测试绿+exe E2E 绿）✅

- **种子工具** `desktop/SeedTool.kt` + gradle 任务 `:desktop:seedTool`（`-PseedArgs="--base-url=... [--model=...]"`）：GET {base}/models 拉模型 → upsert OpenAI provider 进真实数据目录 `%APPDATA%\RikkaHub` → chatModelId/fastModelId 一起指。**必须在应用停止时跑**（DataStore 单进程）。用户的局域网 API `http://192.168.1.21:8080/v1`（无 key，模型 qwen3.8-flash-next）已灌好。
- **exe 真机 E2E 全过**：发消息 202 → assistant 节点带 reasoning+text parts（模型真回复"你好"/"早安"）；`/stream` SSE heartbeat+snapshot；regenerate 出第二分支 selectIndex 切换；pin/stop 200；`regenerate-title` 配好 fastModelId 后生成「你好」。
- **后端新端点**（`SettingsRoutes.kt`，签名加了 `providerManager: ProviderManager`）：`POST /settings/provider`（原始 provider JSON upsert，多态判别字段就是 kotlinx 默认 `"type"`=SerialName）、`/provider/models`（未落库 JSON 直接拉模型列表，返回 `{models:[...]}` 不落库）、`/provider/toggle`、`/provider/delete`、`/model/chat`、`/model/fast`、`/assistant/save`（原始 Assistant JSON upsert）、`/assistant/delete`（拒绝删最后一个）。`configureWebApi`/`WebServerManager` 构造参数随之加 `providerManager`。
- **web-ui 设置页**：路由 `/settings`（routes.ts 注册，Ktor `singlePageApplication()` 天然 fallback）；页面三段：默认模型（chat/fast 下拉即选即存）、提供商列表（AIIcon/类型 badge/模型数/开关/编辑/删除）+ 编辑弹窗（type/name/baseUrl/apiKey + **获取模型**按钮 + 模型列表预览，编辑保留 quotaQuery 等未知字段 spread 透传）、助手列表 + 编辑弹窗（name/模型(可空=全局默认)/systemPrompt）。侧栏底部加齿轮按钮（`SettingsButton`，navigate /settings）。i18n `settings_page.*` 进 `locales/{en-US,zh-CN}/common.json`。
- 测试：`:web:test` 新增 SettingsRoutesTest 2 例（upsert/toggle/delete/模型选择/垃圾 JSON 400/不存在 404 全断言，testApplication+真 SettingsStore+StatusPages）；web-ui `pnpm run typecheck` 绿；全量回归 BUILD SUCCESSFUL。
- 坑（都很疼）：① **残留进程抢 8080 会把你骗到怀疑人生**——旧 exe 半新半旧 jar 时所有 settings 端点回 `500 me/rerere/rikkahub/web/dto/ErrorResponse`（StatusPages 序列化 ErrorResponse 时 NoClassDefFound 把异常消息当 body 吐）。**先杀干净 `RikkaHub` 进程再测**；dev run 与 exe 别同时想占同端口。② SLF4J NOP 会吞掉 Ktor 引擎异常，`:desktop` 加了 `runtimeOnly(libs.slf4j.simple)` 才看得见栈。③ PS5 的 `WebClient` 没有可写的 `ContentType` 属性、`Headers.Add('ContentType',...)` 无效 → 请求没 Content-Type，Ktor 报 "Cannot transform this request's content"，**HTTP 探测一律用 Invoke-WebRequest -ContentType**。④ `SettingsStore.update{}` 里 throw NotFoundException 要配合已安装的 StatusPages 才回 404（测试环境要自己装）。⑤ 多态收 JSON 用 `JsonInstant.decodeFromJsonElement(ProviderSetting.serializer(), json)` 显式传 serializer（reified 重载在 Ktor 里偶尔解析不过来）。⑥ 删掉某 provider 后 `normalized()` **不会**把悬空的 chatModelId 修回去，生成会静默不出 assistant 节点——用 seedTool 重灌即可（web-ui 保存的默认模型端点自带"模型必须存在"校验，正常操作不会悬空）。⑦ `web:processResources` 与 `buildWebUi` 输出同目录要显式 `dependsOn`（Gradle 9 隐式依赖校验会拦）。
- 提交：`7ce2b02`（后端端点+测试+设置页+SeedTool+side bar 入口）。

### 四之七之九、助手详情页（一级 + 六分节二级）（11-27，typecheck+build+exe E2E 绿）✅

- web-ui 新增 `/settings/assistants/:id`（基础信息）与 `/settings/assistants/:id/:section`（prompt/extensions/memory/local-tools 等分节，见 `components/assistant-settings/{shell,basic,prompt,extensions,memory,local-tools}.tsx`）；`lib/assistant-editor.tsx` 提供草稿 hook（无未保存修改时跟随服务端快照）+ 表单原子组件 + `AssistantEditorApi` 类型。i18n `assistant_page.*` en+zh。
- E2E（LAN API）：全字段助手往返 OK；悬空 `quickMessageIds` 服务端 `normalized()` 自动剔除。
- 提交：`d30c817`（+gitignore 清理 `2fb43b4`）。

### 四之七之十、设置页重建为移动端二级菜单（batch 15）（11-27，编译+typecheck+build+patch E2E 绿）✅

- **后端新端点** `POST /settings/patch`（`SettingsRoutes.kt`）：请求体顶层 key 合并进当前 Settings 后整体重新序列化校验（Room 列直存的形态），保留 key `providers`/`assistants` 拒绝（400）。theme/prefs/backup 配置/search/speech/models/prompts 全部写入走这一个端点；保存后 SSE 回推全量快照页面自动刷新。真机验证：themeId/enableAutoTitle/backupReminderConfig/searchCommonOptions/networkSetting 五项一次 patch 全部落盘；`{"providers":[]}` 如期 400。
- **web-ui 菜单结构**（对齐安卓端 SettingPage）：`/settings` 变总览 —— 组「模型与服务」= 提供商与模型(`/settings/providers`)、模型设置(`/settings/models`)、联网搜索(`/settings/search`)、语音服务(`/settings/speech`)；组「助手」= 助手管理(`/settings/assistants`)；组「数据与设置」= 数据备份(`/settings/backup`)、主题设置(`/settings/theme`)、其他设置(`/settings/prefs`)、关于(`/settings/about`)。**MCP 与 Web 服务器两项按要求跳过**。公共外壳 `components/settings/menu.tsx`（SettingsPageShell/MenuGroup/MenuLink）。
- **提供商**：列表页 + 详情页 `/settings/providers/:id`（配置/模型双 tab）：enabled/name/baseUrl/apiKey/customHeaders 行编辑、获取模型按钮、模型编辑器对话框（modelId/displayName/type/输入输出模态/abilities/contextLength 预设 128k/200k/1M/自定义）、底部悬浮保存条、删除。
- **模型设置**：MODEL tab=chat/fast/memory/image/translate/ocr 六个模型下拉 + fast/memory 思考预算 + 自动标题/回复建议开关；PROMPT tab=title/suggestion/translate/ocr 四个提示词卡（可编辑、显示"已修改"、一键重置为安卓端 DEFAULT_* 默认值，默认文案同步自 `core/data/ai/prompts`，存 `lib/default-prompts.ts`）+ 翻译思考预算。
- **联网搜索**：resultSize、服务列表（选中 radio/▲▼ 排序含选中跟随/删除）、添加弹窗覆盖全部 **20 种** SearchServiceOptions（bing_local…custom_js，字段表单按 sealed class 逐类型生成：text/password/number/select/switch/textarea），整数组 patch 保存。
- **语音服务**：TTS/ASR 双 tab，13 种 TTS + 6 种 ASR 类型全配置表单、增删改选、默认播放倍速滑条；试听按钮位 = ComingSoon。
- **数据备份**：本地 tab=ComingSoon（BackupManager 依赖 Android Context，二期）；WebDAV/S3 配置表单 + 备份内容勾选（DATABASE/FILES）；提醒 tab=enabled+间隔(1/3/7/14/30 天)+上次备份时间。
- **主题设置**：配色模式（system/light/dark 走 ThemeProvider）、动态取色开关、7 个预设主题（`lib/theme-presets.ts` 由 `scripts/gen-theme-presets.mjs` 从安卓 `ui/theme/presets` 抽取生成，MD3 roles→shadcn CSS vars 亮/暗两套）、自定义主题 CRUD（primary/secondary/tertiary 取色器 → `@material/material-color-utilities` Hct+ColorSpec2025+TONAL_SPOT 合成整套 MD3 配色，算法复刻安卓 `CustomTheme.generateColorScheme`，`lib/theme-custom.ts`）；`components/settings/theme-sync.tsx` 挂 root 注入 `<style>`。
- **其他设置**：通用（回车发送/自动压缩/跳过裁剪/开发者模式）、界面（16 个 displaySetting 开关 + 背景效果 + 字号滑条 + 长文本阈值）、网络（UA/代理三件套/自动重试）。
- 类型扩展 `app/types/settings.ts`；`lib/settings-patch.ts` 统一 patch 封装；i18n `settings_page.*` +~130 键 en+zh。
- 坑：`@material/material-color-utilities` 内部 import 不带扩展名，Vite SSR 构建 Node 原生解析报 Cannot find module → `vite.config.ts` 加 `ssr.noExternal`。
- 提交：`f1851a6`。

### 四之七之十一、本地备份导出/导入（batch 16）（11-28，编译+typecheck+build+exe E2E 绿）✅

- **`:core` 新包 `data/sync`** 三件套从 app 模块移植：
  - `PendingRestore.kt`：**逐行照搬**（纯 java.io：journal.json + 原子 move 三段式 pending/payload/originals，可中断续跑，失败回滚后隔离到 failed-*）。`root/databaseFile/filesDir` 来自 AppPaths，暂存根目录 `data/backup-restore`。
  - `DatabaseBackup.kt`：requery SQLiteDatabase → `BundledSQLiteDriver().open()` + core 已有 `execSQL/queryRows` 样板。VACUUM INTO 快照、`PRAGMA wal_checkpoint(TRUNCATE)`、`integrity_check` 语义不变。**新增** `repairFtsTokenizer`：安卓备份里的 `message_fts(_rowid)` 是 libsimple `simple` 分词器建的虚表，JVM 无此扩展 → 恢复前直接 DROP（error 状态虚表 DROP 不需要模块指针），Room onOpen 重建 trigram 表，索引由启动后 `rebuildAllIndexes()` 重灌。
  - `BackupManager.kt`：zip 契约不变（`settings.json`+`launchCount` 字段、`rikka_hub.db`、upload/skills/fonts/media_creation，后两者含子目录、跳过 `.part`）；快照改走 `useWriterConnection { usePrepared("VACUUM main INTO ?") }`；导入校验=normalize → 合成 AppPaths 开 `AppDatabaseFactory.create` 跑迁移 → 关连接清 sidecar。
- **`:web` 新路由** `BackupRoutes.kt`：`POST /backup/export`（JSON `{includeDatabase,includeFiles}` → zip 附件下载）、`POST /backup/import`（multipart，2GB 上限流式落盘）、`GET /backup/status`（是否有挂起恢复）。`configureWebApi/WebServerManager` 加可选参 `backupManager`。
- **`:desktop`**：`Main.kt` 在任何 DB/SettingsStore 消费者创建前 `BackupManager.applyPendingRestore(paths, JsonInstant)`，恢复成功则后台 `rebuildAllIndexes()`；`DesktopApp` 组装 BackupManager。
- **web-ui**：本地 tab 实装（数据库/聊天文件开关 + 导出 blob 下载 + 文件导入 confirm → 重启提示 + 挂起恢复横幅，`api.postBlob` 新增）；**tab 顺序调整为 WebDAV 第一、本地第二（主推 WebDAV）**；`/settings` 总览头部加返回主页按钮。i18n en+zh。
- **E2E**：导出 zip 含 settings.json(含 launchCount)+rikka_hub.db+upload png → 导入 pending 落地 → 杀进程重启 → 日志 `applied pending backup restore`、pending 目录清空、themeId 回滚到备份时值、会话数 zip=live=5、上传附件回原文件、重命名会话写库 OK。UI 侧导出/导入按钮 toast+横幅全绿。
- 坑：① Room3 连接池打开**暂存校验库**后会留下 `<name>.lck` 和 `cache/` 目录，不清掉会被 `buildEntries` 判成非法数据库路径、下次启动安装失败 → `stageRestore` 发布前把 database 目录下除 `rikka_hub(-journal)` 外的文件全删。② `SQLiteStatement` 取列是 `getText/getLong` 不是 `getString/cursor.*`。③ Room builder 不连库，`createStagedRoomDatabase` 后必须真执行一条 `SELECT 1` 才触发建连接+迁移。
- 提交：`b6b792a`。

### 四之七之十二、WebDAV 实时同步（live 协议 + :sync-server 测试后端）（11-28，编译+sync-server 冒烟+桌面 E2E 全场景绿）✅

- **协议**（`docs/LIVE_SYNC_PROTOCOL.md`）：`<WebDavConfig.path>/live/` 对象存储布局，`manifest.json` 为唯一枚举入口（每对象 sha256/size/updatedAt）；会话/记忆/文件为每实体对象，设置/文件夹/收藏为整对象 LWW；三方合并（本地/远端/基线）冲突输家先复制进 `conflicts/<path>@<rev>` 再 last-writer-wins；manifest 经 tmp+MOVE 原子写（不支持 MOVE 的服务器降级直写）；基线持久化 `dataDir/live-sync/baseline-<deviceId>.json`，deviceId 持久化 `dataDir/sync-device-id`。
- **`:core` 数据面**：`data/sync/live/`（LiveSyncEngine 每轮「拉 manifest→本地 marker diff→先拉后推→删除传播→条件写 manifest」、6 个 SyncObjectSource、LiveSyncService 30s 轮询 + 5s debounce、WebDavSyncStorage 复用 JVM WebDavClient）。开关 `webDavConfig.liveSyncEnabled`。
- **`:web`**：`/api/sync/{status,run,test}`（typed DTO）。**web-ui**：WebDAV tab 内嵌 LiveSyncPanel（开关/状态轮询/测试连接/立即同步）+ i18n en+zh。
- **`:sync-server`**：独立 WebDAV 子集测试后端（OPTIONS/GET/HEAD/PUT/MKCOL/DELETE/PROPFIND(0/1)/MOVE + Basic Auth），产品化路线见其 README。
- **E2E 全场景绿**（桌面 ↔ sync-server，19080）：①首推 91 对象（16 会话+72 附件+设置+记忆）；②无变更轮**零写入**（曾每 30s 白写一次 manifest，修复为仅变更/修复时写）；③远端改→拉取生效；④双端同改→conflicts/ 副本 + LWW；⑤远端删→本地删（曾 bug：push 循环复活已删对象，修：push 前快照 remoteDeleted 集跳过；护栏：manifest 整个缺失视为服务端重置、只重推不传播删除）；⑥删除传播后再跑全零静默收敛。
- 坑：① 会话改标题/置顶**不推进 updateAt**，marker 必须拼 title+isPinned（`9c68af5`）；② `/api/sync` 响应用混型 map 会被 kotlinx 拒绝序列化，必须 typed DTO；③ 模拟「手机改数据」要把对象内 `updateAt` 也推到未来，否则按 updatedAt 仲裁引擎正确拒收过期远端版本；④ 手动改 manifest JSON 别用 PowerShell 单引号串拼 `\"`（字面反斜杠直接炸 JSON，炸了引擎会当空 manifest 全量重推——容错正确但场面惊人）。
- 提交：`1afeb33` `2a4b44b` `200c72e` `a39dd82` `7dcdaea` `e26e697` `9c68af5`。

### 四之七之十三、助手记忆库 Web 化（记忆文件 CRUD + 整理入口）（11-28，编译+typecheck+API E2E 绿）✅

- **发现**：`:core` 的数据面早就齐了（MemoryRepository 乐观锁写 / MemoryTools 6 工具 / MemoryConsolidator+Scheduler auto-dream 均已接线 ChatService），web-ui 只剩「记忆文件」tab 挂 ComingSoon，缺 Web API 与 UI。
- **`:web` 新 `MemoryRoutes.kt`**：`GET /memory/files`（列表+整理状态）、`GET/POST/DELETE /memory/file`（写走 `MemoryFile.contentWith` 拼 frontmatter、带 version 乐观锁→409、非法路径→400）、`GET /memory/consolidation`、`POST /memory/organize`（fire-and-forget，前端 3s 轮询 running）。assistantId→memoryId 解析（开全局记忆时归并 `__global__`）。`configureWebApi/WebServerManager` 加可选参 `memoryRepository`+`memoryConsolidationScheduler`；`:desktop` 把 scheduler 提为成员复用。
- **web-ui `assistant-settings/memory.tsx` 实装**：按目录分组列表（复刻 core `groupByDirectory` 的固定文件置顶+目录序）、编辑对话框（标题/别名/描述/正文，对齐安卓编辑页）、删除确认、「立即整理」+待整理轮数/上次整理状态行。i18n en+zh。
- **E2E**：11 个手机导入的记忆文件正确列出；新建→读回→带版本覆盖→过期版本 409→非法路径 400→删除→列表干净，全绿。
- 坑：web-ui 无 `common.cancel` 这类根键（用 `settings_page.cancel/save` + `assistant_page.delete`）。
- 提交：`4d640c4` `65bc91f`。
- **jpackage 镜像回归**（11-28 深夜）✅：`:desktop:jpackageImage` 重打并 robocopy 覆盖 `D:\RikkaHub\`；新 exe 起来后 `/api/sync/run` 零变更全绿（rev 43 续跑）、`/api/memory/*` 11 文件正常、记忆 UI 点击导航全路径渲染正确零控制台错误（此前旧安装版这些路由全 404）。

### 四之七之十四、联网搜索 JVM 修复（11-29，:search 冒烟测试真网络绿）✅

- 症状：桌面端聊天里 Bing 联网搜索工具报错 `restricted header name: "Connection"`。
- 根因：Jsoup 在 JVM 上走 JDK `HttpURLConnection`（底层 java.net.http），`Connection` 是受限头直接抛异常；安卓走 OkHttp 无此限制，所以同一份 `BingSearchService.kt` 只在桌面炸。keep-alive 本就是默认值，删掉 `search/.../BingSearchService.kt:50` 那行即可。
- 验证：临时 JUnit 冒烟测试（真网络）返回 10 条结果，跑完即删；重打 jpackage 覆盖安装。提交 `6754167`。

### 四之七之十五、V1.1：Bing 搜索源强化 + 版本化发布（11-29，三查询冒烟绿）✅

- 定版：V1.0 = `9c68af5`+`6754167` 的 jpackage 镜像（用户已搬至 `D:\RikkaHub\Rikkahub 1.0`）。
- **Bing 源强化**（只动 `BingSearchService.kt`）：广告块过滤（b_ad/data-bing-ad/「广告」徽标）、`ck/a` 跳转链接还原成真实 URL（base64url 解 `u=`）、www/cn 双节点轮换、空结果/异常退避重试×3（防限流）、captcha 页检测给出明确报错、按主机+路径去重、snippet 多级选择器兜底。
- 坑：jsoup 1.23 方法签名带 jspecify `@Nullable`，JVM 模块编译要 `compileOnly("org.jspecify:jspecify:1.0.0")` 否则报 `MISSING_DEPENDENCY_IN_INFERRED_TYPE_ANNOTATION`（Android 构建不受影响）。
- 版本号：`project.version = 1.1.0`、jpackage `--app-version` 参数化、关于页文案改 V1.1（zh+en）。
- **发布布局**：1.1 装到全新平行目录 `D:\RikkaHub\Rikkahub 1.1`（1.0 保持原位可随时回滚，两者共享 AppData 数据目录，同步 rev 连续）。
- 冒烟：南宁天气 / 无空格变体 / kotlin coroutines 三查询各 10 条干净结果，无 ck/a 泄漏、无广告混入、去重生效。提交 `b9dcec0`。

### 四之七之一、:core 下一批（建议顺序）

1. ~~MCP 运行时~~ ✅（见「四之七之二」）
2. ~~`data/ai/tools` + `ChatRequestFactory` + `MemoryConsolidator`~~ ✅（见「四之七之三」「四之七之四」）
3. ~~`service/ChatService`~~ ✅（见「四之七之五」；**:core 大件到此全部搬完**，剩 MediaCreationRepository 等小件）
4. ~~WebApi 端点搬到 `:web`~~ ✅（见「四之七之六」）；~~`:desktop` 桌面壳~~ ✅（见「四之七之七」，dev 跑 `gradlew :desktop:run`，打包 `gradlew :desktop:jpackageImage --no-configuration-cache`）
5. ~~真机过 web-ui 主流程~~ ✅（见「四之七之八」：聊天/分支/标题/SSE 全通，提供商/助手 CRUD 设置页已做）；剩：Mermaid 渲染、附件上传预览验证、MediaCreationRepository 接线、ProviderAccountManager（账号登录型 provider）、~~备份导入~~ ✅ 本地导出/导入已做（见「四之七之十一」，JVM→JVM 往返绿；真实 Android 备份文件回归仍待测）；云端 WebDAV/S3 备份执行（配置 UI 已有，同步引擎未搬）；二期：workspace(WSL2/SSH)、terminal(pty4j)、speech 按需

## 五、待验证的点 ⚠️

1. ~~Room 3 KMP 坐标/包名~~ → **已验证**（见「四、2」「四之二」）。~~34 个 schema 迁移链 diff 回归~~ → **已验证一致**（Room3 未改写 34.json）。剩余：真实 Android v≤33 备份库在桌面端跑迁移链的端到端回归（二期随导入功能做）
2. ~~DataStore Preferences 的 JVM 版（上游 1.3.0）在 Windows 路径下的行为~~ → **已验证**（`:core` SettingsStoreTest 绿，见「四之五」）
3. `Ktor CIO SSE` 长连接 + web-ui 手写 SSE 解析（带 Authorization 头）桌面浏览器实测
4. ~~quickjs-kt-jvm 的 `quickjs-kt-jvm:1.0.15` 坐标是否存在于 jitpack/mavenCentral~~ → **已验证**：Maven Central 有（1.0.15 在，最新 1.0.18），Windows 原生库实测可用（见「四之七之三」）
5. imageio-webp 读 webp、metadata-extractor 读 EXIF 的真实图片单测（可用 ai/src/test 现成语料）
6. MCP SDK `com.github.rikkahub.mcp-kotlin-sdk:kotlin-sdk-client:0.15.0-rikka.4`（jitpack fork）是否有 JVM 产物（app 层用到，抽 core 时会撞上） → 已确认：module metadata 有 jvmApiElements/jvmRuntimeElements，JVM 产物可用（见四之七）
7. `DefaultProviders.kt` 混着 Compose 的提供商默认列表需要拆分（还没动）
8. ~~中文路径对 Gradle 的影响~~ → **已确认必炸并解决**：见「三之一」，仓库已迁 `D:\dev\rikkahub`。pnpm 构建 web-ui 用 ASCII 路径后理论无碍，出包时再验
9. **Android 备份 .db 导入**：导入通道已上线（见「四之七之十一」），FTS `simple`→`trigram` 修复已写（DROP 旧虚表 + onOpen 重建 + rebuildAllIndexes），但**尚未拿一份真实 Android 端备份 zip 端到端回归**（含 v≤33 旧 schema 迁移链）

## 六、快速恢复现场

```powershell
cd D:\dev\rikkahub\rikkahub-master
.\gradlew :common:test :document:build :mediagen:build :oauth:test :ai:build :search:test :web:classes --console=plain
# 日志: D:\dev\rikkahub\build-modules.log
# git log 查看阶段提交; 三份上游分析报告（子模块可移植性/数据层耦合/Web架构）的关键结论已浓缩进本文档第四节
```
