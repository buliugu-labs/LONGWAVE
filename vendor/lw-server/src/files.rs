//! FilesManager 等价物：托管文件的命名/落盘/MIME 推断。
//! 逐表对齐 Kotlin core::data::files::FileUtils（MIME_BY_EXTENSION / buildUuidFileName /
//! toFileUrl）与 FilesRoutes.kt 的 guessContentType（注意：两者是**不同的表**，别合并）。

use std::path::Path;

use uuid::Uuid;

/// Kotlin FileFolders.UPLOAD
pub const UPLOAD_FOLDER: &str = "upload";

/// FilesRoutes.kt: MAX_UPLOAD_FILE_SIZE_BYTES
pub const MAX_UPLOAD_FILE_SIZE_BYTES: usize = 20 * 1024 * 1024;

/// FileUtils.MIME_BY_EXTENSION（插入序 = EXTENSION_BY_MIME 反查取首个的语义序，勿重排）
const MIME_BY_EXTENSION: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
    ("pdf", "application/pdf"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("ppt", "application/vnd.ms-powerpoint"),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("epub", "application/epub+zip"),
    ("zip", "application/zip"),
    ("rar", "application/vnd.rar"),
    ("7z", "application/x-7z-compressed"),
    ("gz", "application/gzip"),
    ("tar", "application/x-tar"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("m4a", "audio/mp4"),
    ("flac", "audio/flac"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
    ("avi", "video/x-msvideo"),
    ("mov", "video/quicktime"),
    ("mkv", "video/x-matroska"),
    ("txt", "text/plain"),
    ("md", "text/markdown"),
    ("csv", "text/csv"),
    ("json", "application/json"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("xml", "text/xml"),
    ("yaml", "text/yaml"),
    ("yml", "text/yaml"),
    ("js", "text/javascript"),
    ("ts", "text/typescript"),
    ("py", "text/x-python"),
    ("log", "text/plain"),
];

/// FileUtils.EXTENSION_BY_MIME：groupBy 保序后取每组第一个扩展名
fn extension_for_mime(mime: &str) -> Option<&'static str> {
    MIME_BY_EXTENSION
        .iter()
        .find(|(_, m)| *m == mime)
        .map(|(e, _)| *e)
}

/// FilesRoutes.guessContentType（另一张表，path/{...} 无托管记录时的兜底）
pub fn guess_content_type(extension: &str) -> &'static str {
    let ext = extension.to_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "txt" | "log" | "conf" | "config" | "diff" | "patch" => "text/plain",
        "md" => "text/markdown",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "xml" => "text/xml",
        "csv" => "text/csv",
        "yml" | "yaml" => "text/yaml",
        "ini" | "toml" | "env" => "text/plain",
        "go" | "py" | "rs" | "java" | "kt" | "c" | "cpp" | "h" | "cs" | "rb" | "php" | "swift"
        | "dart" | "scala" | "sh" | "bash" | "zsh" | "js" | "ts" | "tsx" | "jsx" | "vue"
        | "scss" | "less" | "sql" | "graphql" | "proto" => "text/plain",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        _ => "application/octet-stream",
    }
}

/// FilesRoutes.sanitizeDisplayName：掐掉路径分隔符前缀，剥控制字符，空则 "file"
pub fn sanitize_display_name(file_name: &str) -> String {
    let mut normalized = file_name;
    if let Some((_, tail)) = normalized.rsplit_once('/') {
        normalized = tail;
    }
    if let Some((_, tail)) = normalized.rsplit_once('\\') {
        normalized = tail;
    }
    let stripped: String = normalized
        .chars()
        .filter(|c| !matches!(c, '\0'..='\u{1F}' | '\u{7F}'))
        .collect();
    if stripped.is_empty() {
        "file".to_string()
    } else {
        stripped
    }
}

/// FileUtils.buildUuidFileName：`<uuid v4>.<ext>`；ext 优先取文件名后缀，其次 MIME 反查，最后 bin
pub fn build_uuid_file_name(display_name: Option<&str>, mime: Option<&str>) -> String {
    let ext_from_name = display_name.map(|n| match n.rfind('.') {
        Some(i) if i + 1 < n.len() => &n[i + 1..],
        _ => "",
    });
    // Kotlin: takeIf { it.isNotBlank() && it != displayName } —— "xxx" 无点取 ""；
    // rfind('.') 取最后一个点之后的部分，与 substringAfterLast('.') 一致
    let ext_from_name = ext_from_name.filter(|e| !e.trim().is_empty() && Some(*e) != display_name);
    let ext_from_mime = mime
        .map(|m| m.to_lowercase())
        .map(|m| m.split(';').next().unwrap_or("").trim().to_string())
        .and_then(|m| extension_for_mime(&m))
        .map(|e| e.to_string());
    let ext = ext_from_name
        .map(|e| e.to_lowercase())
        .or(ext_from_mime)
        .unwrap_or_else(|| "bin".to_string());
    format!("{}.{}", Uuid::new_v4(), ext)
}

/// FileUtils.toFileUrl：本地绝对路径 → `file:///` 正斜杠 URL（近似 JDK File.toURI 的转义集）
pub fn to_file_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let body: String = s
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'!'
            | b'$'
            | b'&'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b';'
            | b'='
            | b':'
            | b'@'
            | b'/' => String::from(b as char),
            _ => format!("%{:02X}", b),
        })
        .collect();
    if body.starts_with('/') {
        // unix 绝对路径：file:///a/b（等价 "file://" + "/a/b"）
        format!("file://{body}")
    } else {
        format!("file:///{body}")
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_name_ext_from_name_then_mime_then_bin() {
        let n = build_uuid_file_name(Some("photo.JPG"), None);
        assert!(n.ends_with(".jpg"), "{n}");
        let n = build_uuid_file_name(Some("noext"), Some("image/png"));
        assert!(n.ends_with(".png"), "{n}");
        let n = build_uuid_file_name(Some("noext"), Some("application/x-unknown"));
        assert!(n.ends_with(".bin"), "{n}");
        // mime 带 charset 参数也要能反查
        let n = build_uuid_file_name(None, Some("text/plain; charset=UTF-8"));
        assert!(n.ends_with(".txt"), "{n}");
        // uuid 形式：<8-4-4-4-12>.ext
        let stem = n.split('.').next().unwrap();
        assert_eq!(stem.matches('-').count(), 4);
    }

    #[test]
    fn display_name_sanitize() {
        assert_eq!(sanitize_display_name("a\\\\b\\c.txt"), "c.txt");
        assert_eq!(
            sanitize_display_name("dir/sub/n&#e;🔒🖺x.txt"),
            "n&#e;🔒🖺x.txt"
        );
        assert_eq!(sanitize_display_name(&format!("bad\0\x01name")), "badname");
        assert_eq!(sanitize_display_name("\0"), "file");
    }

    #[test]
    fn file_url_shape() {
        let u = to_file_url(Path::new(
            r"C:\Users\me\AppData\Roaming\Longwave\files\upload\u.png",
        ));
        assert_eq!(
            u,
            "file:///C:/Users/me/AppData/Roaming/Longwave/files/upload/u.png"
        );
        // 空格必须 %20（web-ui 的 /files/ 截取正则依赖 URL 合法）
        let u = to_file_url(Path::new(r"C:\a b\files\upload\u.png"));
        assert!(u.contains("/files/upload/u.png"), "{u}");
        assert!(u.contains("%20"), "{u}");
    }

    #[test]
    fn ext_for_mime_picks_first_in_table_order() {
        // image/jpeg 的表内首个扩展名是 jpg（不是 jpeg）
        assert_eq!(extension_for_mime("image/jpeg"), Some("jpg"));
        assert_eq!(extension_for_mime("application/octet-stream"), None);
    }
}
