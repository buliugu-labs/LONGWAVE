# RikkaHub 实时同步协议（Live Sync v1）

> 目标：任意数量的设备（PC / Android）通过 WebDAV（或任何 KV 型对象存储）
> 对等同步聊天数据，改动秒级~分钟级扩散，无需手动点"备份/恢复"。
> 本文件是平台无关规范：移动端按同一协议实现数据面即可与桌面端互通。

## 1. 存储布局

挂在现有 `WebDavConfig`（url/username/password）之下，与旧的整包备份文件并存。服务端按用户隔离存储根，客户端不再配子目录（path 字段已移除）：

```
<用户 WebDAV 根>/
├── backup_*.zip                 # 旧式整包备份（保留，手动导出用）
└── live/                        # 实时同步根（LIVE_DIR_NAME）
    ├── manifest.json            # 唯一枚举入口：path -> {hash,size,updatedAt}
    ├── manifest.json.tmp-<dev>-<seq>   # 写 manifest 的临时对象（MOVE 用）
    ├── settings.json            # 全局设置快照
    ├── folders.json             # 会话文件夹
    ├── conversations/<id>.json  # 单会话（含全部消息节点）
    ├── memories/<assistantId>.json     # 单助手的记忆文件集合
    ├── files/<相对路径>          # 聊天附件（upload/xxx.png 等）
    └── conflicts/<path>@<rev>   # 双端同改时输家副本（不自动应用，仅供找回）
```

要点：

- **manifest 是唯一枚举入口**。设备每轮只 GET 一个 `manifest.json` 就知道云端全集
  及每个对象的 sha256/大小/更新时间，只拉差异对象 → 30s 轮询的成本约等于 1 次 GET。
- 对象按路径寻址、内容可覆盖写（非严格内容寻址），`hash` 字段用于 diff。
- `files/` 内路径与 `FilesManager` 的相对路径一一对应（如 `files/upload/adcd.png`）。

## 2. manifest.json

```jsonc
{
  "version": 1,
  "revision": 42,          // 每次写 +1，幂等排查/冲突副本命名用
  "updatedAt": 1764312345000,
  "writer": "desktop-a1b2",// 设备标识（诊断用）
  "objects": {
    "settings.json":            { "hash": "<sha256hex>", "size": 22247, "updatedAt": 1764312340000 },
    "conversations/<uuid>.json":{ "hash": "...", "size": 8123, "updatedAt": 1764312341000 }
  }
}
```

`updatedAt` 是**对象内容在源设备的最后修改墙钟时间**（会话取 `conversation.updateAt`，
设置取写入时刻，文件取 mtime），是冲突仲裁的唯一依据。

### manifest 原子写

`PUT manifest.json.tmp-<dev>-<n>` → `MOVE` 覆盖正式名。服务器不支持 MOVE（405/501，
部分坚果云网关）时降级为直接覆盖 PUT——最坏情况是别设备读到半写 manifest，
下一轮会自愈（对象存在性以本地 apply 为准，读失败/解析失败按空 manifest 起）。

## 3. 同步循环（每轮，engine 平台无关）

```
确保 live/ 存在
GET manifest.json                      → remote 表
enumerateLocal()                       → path -> 廉价 marker（不序列化正文）
  marker 未变 → 沿用上轮 hash；变了才 readLocal 重算 hash
三方合并（对象粒度）：
  remote 变化 & 本地 == 基线      → 拉取应用
  本地变化 & remote == 基线       → 推送
  两边都变                        → updatedAt 大者赢：
      输家文本对象复制 conflicts/ 后覆盖（last-writer-wins）
      二进制对象（files/）不做冲突复制（内容寻址不了，直接 LWW）
本地删除（基线有、枚举没有）        → DELETE 远端 + 出 manifest
远端删除（基线有、manifest 没有）   → deleteLocal + 出基线
写新 manifest（tmp+MOVE）
baseline := 本轮收敛后的全量对象表（磁盘持久化，重启后仍能感知"本地删除"）
```

触发方式（桌面端实现，移动端同语义）：

- **推触发**：数据面在会话保存/设置写入处打脏标记 → 引擎 debounce（默认 5s）+
  最小间隔合并后触发一轮。
- **拉触发**：常驻循环每 30s 一轮；拉到的变化通过 `SettingsStore`/Repository 写入
  本地，UI 经既有 Flow/SSE 自动刷新，不需要额外通知机制。

## 4. 冲突语义细则

- 粒度是**单对象**（单会话/单记忆集/单附件），不是整库 → 两台设备聊不同会话永不冲突。
- `settings.json` 是单对象，双端同改设置时整包 last-writer-wins（输家全文进 conflicts/）。
  可接受：设置很少同刻双改；移动端接入后若在意可再拆对象。
- conflicts/ 只写不读不删（保留最近 N 版留待后续策略），UI 至少要在"云端有冲突副本"时提示。
- 附件按相对路径寻址：同名不同内容 = LWW。跨端引用一致性靠 applyRemote 后重扫 DB 引用。

## 5. 首轮语义

- 云端 `live/` 为空 → 本地全量推（等价一次备份）。
- 本地全新（无基线且会话数=0）→ 按 manifest 全量拉（等价一次恢复），拉完即对齐。
- 全新设备 + 本地非空（如刚从旧版备份恢复）→ 按时间戳逐对象仲裁，等效双向首轮合并。

## 6. 传输层对服务器要求

必需：Basic Auth、GET/PUT/DELETE、MKCOL（幂等容 405）、HEAD 或 PROPFIND 探活。
可选：MOVE（缺则 manifest 降级覆盖写）。
不需要：目录递归删除、锁、Range。
坚果云写频限制（~500 次/天）不适合本模式，NAS/Nextcloud/群晖皆可。

## 7. 对象内容格式

对象正文是 kotlinx.serialization JSON（`ignoreUnknownKeys=true, encodeDefaults=true`），
模型复用 `Conversation`/`Assistant`/`MemoryFile` 等既有 @Serializable 类；
文件对象是原始字节。跨端必须同 schema——Android 与桌面同仓同源即天然一致；
版本号不同步时靠 ignoreUnknownKeys 容忍新增字段，删改字段需升 protocol version。
