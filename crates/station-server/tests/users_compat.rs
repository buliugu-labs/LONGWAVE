//! 存量数据兼容：Kotlin 参照实现写出的 `users.json` 必须能被 Rust 版直接读取。

use station_server::users::{UserStore, hash_password};

#[test]
fn reads_kotlin_users_json_and_preserves_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("users.json");
    let hash = hash_password("secret123").unwrap();
    let json = format!(
        r#"{{
  "version": 1,
  "users": [
    {{ "name": "rikka", "hash": "{hash}", "admin": true, "createdAt": 1764312340000 }}
  ]
}}"#
    );
    std::fs::write(&path, json).unwrap();

    let store = UserStore::load(&path).unwrap();
    let entry = store
        .verify("rikka", "secret123")
        .expect("password must verify");
    assert!(entry.admin);
    assert_eq!(entry.created_at, 1_764_312_340_000);

    // 改密：admin 标记与 createdAt 保留（与 Kotlin upsert 语义一致）
    store.upsert("rikka", "newpass456", false).unwrap();
    let reloaded = UserStore::load(&path).unwrap();
    let entry = reloaded.verify("rikka", "newpass456").unwrap();
    assert!(entry.admin);
    assert_eq!(entry.created_at, 1_764_312_340_000);
    assert!(reloaded.verify("rikka", "secret123").is_none());
}

#[test]
fn unknown_fields_in_users_json_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("users.json");
    let hash = hash_password("pass1234").unwrap();
    // 未来字段（如 token 列表）不应让旧版解析失败
    std::fs::write(
        &path,
        format!(
            r#"{{"version":2,"users":[{{"name":"alice","hash":"{hash}","admin":false,"createdAt":1,"futureField":"x"}}]}}"#
        ),
    )
    .unwrap();

    let store = UserStore::load(&path).unwrap();
    assert!(store.verify("alice", "pass1234").is_some());
}
