//! WebDAV 数据根目录的运行时可变持有者（S2 管理端「切换存储目录」用）。
//!
//! 设计要点（对齐 Kotlin 参照实现）：
//!  - 每请求取一次快照；切换后新请求走新路径，传输中的请求仍落旧路径。
//!  - `switch_to` 先搬数据、全部成功后才换指针；失败尽力回滚，绝不半新半旧。
//!  - 顶层逐个 move（同盘瞬移）；跨卷降级 copy + delete。
//!  - 拒绝新根与旧根互相包含。

use std::path::{Path, PathBuf};
use std::sync::RwLock;

pub struct StorageRoot {
    current: RwLock<PathBuf>,
}

impl StorageRoot {
    pub fn new(initial: impl AsRef<Path>) -> Self {
        let path = absolute(initial.as_ref());
        Self {
            current: RwLock::new(path),
        }
    }

    pub fn current(&self) -> PathBuf {
        self.current.read().unwrap().clone()
    }

    /// 切换存储根并搬数据。`Ok(())` 含「目标与当前相同」的 no-op；
    /// `Err(reason)` 时当前根保持不变。
    pub fn switch_to(&self, new_path: &str) -> Result<(), String> {
        let old = self.current();
        let new = absolute(Path::new(new_path));
        if new == old {
            return Ok(());
        }
        if new.starts_with(&old) {
            return Err(format!(
                "new root cannot be inside current root ({})",
                old.display()
            ));
        }
        if old.starts_with(&new) {
            return Err(format!(
                "new root cannot contain current root ({})",
                old.display()
            ));
        }

        std::fs::create_dir_all(new.parent().unwrap_or(&new))
            .map_err(|e| format!("cannot create parent of {}: {e}", new.display()))?;
        if new.is_dir()
            && new
                .read_dir()
                .map(|mut d| d.next().is_some())
                .unwrap_or(false)
        {
            return Err(format!("target directory not empty: {}", new.display()));
        }
        std::fs::create_dir_all(&new)
            .map_err(|e| format!("cannot create {}: {e}", new.display()))?;

        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new(); // dst -> src
        let result = (|| -> std::io::Result<()> {
            if old.is_dir() {
                for entry in std::fs::read_dir(&old)? {
                    let src = entry?.path();
                    let Some(name) = src.file_name() else {
                        continue;
                    };
                    let dst = new.join(name);
                    move_recursively(&src, &dst)?;
                    moved.push((dst, src));
                }
            }
            Ok(())
        })();

        if let Err(e) = result {
            for (dst, src) in moved.iter().rev() {
                let _ = move_recursively(dst, src);
            }
            return Err(format!(
                "failed to migrate {} -> {}: {e}",
                old.display(),
                new.display()
            ));
        }

        *self.current.write().unwrap() = new;
        Ok(())
    }
}

fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    }
}

fn move_recursively(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            // 跨卷（EXDEV）等场景降级 copy + delete
            copy_recursively(from, to)?;
            if from.is_dir() {
                std::fs::remove_dir_all(from)
            } else {
                std::fs::remove_file(from)
            }
        }
    }
}

fn copy_recursively(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_recursively(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(from, to)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_moves_data_and_updates_pointer() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old");
        let new = dir.path().join("new");
        std::fs::create_dir_all(old.join("rikka/live")).unwrap();
        std::fs::write(old.join("rikka/live/settings.json"), "v1").unwrap();

        let root = StorageRoot::new(&old);
        root.switch_to(new.to_str().unwrap()).unwrap();
        assert_eq!(root.current(), new);
        assert_eq!(
            std::fs::read_to_string(new.join("rikka/live/settings.json")).unwrap(),
            "v1"
        );
        assert!(!old.join("rikka/live/settings.json").exists());
    }

    #[test]
    fn rejects_nested_roots_and_non_empty_target() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old");
        std::fs::create_dir_all(&old).unwrap();
        let root = StorageRoot::new(&old);

        assert!(
            root.switch_to(old.join("inside").to_str().unwrap())
                .is_err()
        );

        let busy = dir.path().join("busy");
        std::fs::create_dir_all(&busy).unwrap();
        std::fs::write(busy.join("keep.txt"), "x").unwrap();
        assert!(root.switch_to(busy.to_str().unwrap()).is_err());
        assert_eq!(root.current(), old);
    }
}
