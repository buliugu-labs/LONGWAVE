//! 同步访问日志：内存环形缓冲（S2 WebUI 实时查）+ 可选 JSONL 落盘（重启不丢、可审计）。
//!
//! 只记录会改动数据面的请求（PUT/DELETE/MOVE/MKCOL）+ 鉴权失败，读请求不进日志防爆量。

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

const MEMORY_CAPACITY: usize = 500;
const MAX_LINES_PER_FILE: usize = 50_000;
const MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub ts: i64,
    pub user: String,
    pub method: String,
    pub path: String,
    pub status: u16,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bytes: u64,
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

struct Inner {
    ring: VecDeque<LogEntry>,
    writer: Option<File>,
    lines: usize,
}

pub struct SyncAccessLog {
    inner: Mutex<Inner>,
    file: Option<PathBuf>,
}

impl SyncAccessLog {
    pub fn new(log_file: &str) -> Self {
        let file = if log_file.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(log_file))
        };
        let mut ring = VecDeque::new();
        if let Some(path) = &file {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(f) = File::open(path) {
                let lines: Vec<String> = BufReader::new(f).lines().map_while(Result::ok).collect();
                for line in lines.iter().rev().take(MEMORY_CAPACITY).rev() {
                    if let Ok(entry) = serde_json::from_str::<LogEntry>(line) {
                        ring.push_back(entry);
                    }
                }
            }
        }
        Self {
            inner: Mutex::new(Inner {
                ring,
                writer: None,
                lines: 0,
            }),
            file,
        }
    }

    pub fn record(&self, entry: LogEntry) {
        let mut inner = self.inner.lock().unwrap();
        inner.ring.push_back(entry.clone());
        while inner.ring.len() > MEMORY_CAPACITY {
            inner.ring.pop_front();
        }

        let Some(path) = &self.file else {
            return;
        };
        // 日志失败绝不影响同步主流程
        let _ = (|| -> std::io::Result<()> {
            let need_rotate = inner.lines >= MAX_LINES_PER_FILE
                || std::fs::metadata(path)
                    .map(|m| m.len() >= MAX_BYTES)
                    .unwrap_or(false);
            if need_rotate {
                inner.writer = None;
                if inner.lines >= MAX_LINES_PER_FILE && path.is_file() {
                    // 简单轮换：当前文件改名 .1，新起一个
                    let mut rotated = path.as_os_str().to_owned();
                    rotated.push(".1");
                    let _ = std::fs::rename(path, PathBuf::from(rotated));
                }
                inner.lines = 0;
            }
            if inner.writer.is_none() {
                inner.writer = Some(OpenOptions::new().create(true).append(true).open(path)?);
            }
            if let Some(w) = inner.writer.as_mut() {
                let line = serde_json::to_string(&entry)?;
                w.write_all(line.as_bytes())?;
                w.write_all(b"\n")?;
                inner.lines += 1;
            }
            Ok(())
        })();
    }

    pub fn recent(&self, limit: usize) -> Vec<LogEntry> {
        let inner = self.inner.lock().unwrap();
        inner
            .ring
            .iter()
            .rev()
            .take(limit.clamp(1, MEMORY_CAPACITY))
            .cloned()
            .collect()
    }

    pub fn path(&self) -> Option<&Path> {
        self.file.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(method: &str) -> LogEntry {
        LogEntry {
            ts: 1,
            user: "rikka".into(),
            method: method.into(),
            path: "live/x".into(),
            status: 204,
            bytes: 0,
        }
    }

    #[test]
    fn ring_keeps_newest_first() {
        let log = SyncAccessLog::new("");
        for m in ["PUT", "DELETE", "MOVE"] {
            log.record(entry(m));
        }
        let recent = log.recent(10);
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].method, "MOVE");
        assert_eq!(recent[2].method, "PUT");
    }

    #[test]
    fn jsonl_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("access.log");
        let log = SyncAccessLog::new(path.to_str().unwrap());
        log.record(LogEntry {
            bytes: 42,
            ..entry("PUT")
        });
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"method\":\"PUT\""));
        assert!(text.contains("\"bytes\":42"));

        let reloaded = SyncAccessLog::new(path.to_str().unwrap());
        assert_eq!(reloaded.recent(10).len(), 1);
        assert_eq!(reloaded.recent(10)[0].bytes, 42);
    }
}
