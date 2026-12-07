//! M6-d 文档解析（document 模块 Rust 移植）：PDF / DOCX / PPTX / EPUB → 文本。
//!
//! 接线点 = build_step 里 placeholders 之后、template 之前（对齐 Kotlin
//! ChatRequestFactory.inputTransformers 顺序里 DocumentAsPromptTransformer 的位次）：
//! 消息里的 Document part → 解析文本 → `<UploadFile>` 文本块插到 parts 头部。
//! 仅影响发给模型的请求副本，入库的原始消息不动（Kotlin transformer 同款语义）。
//!
//! 解析器逐函数移植自安卓 document 模块（XmlPullParser → quick-xml）：
//! - DOCX/PPTX/EPUB：输出为 markdown 风格文本；解析异常内嵌 "Error parsing X: ..." 字符串
//! - PDF：手写抽取器在 Rust 侧不重写，用 pdf-extract（能力面覆盖 CMap/加密/增量更新）；
//!   失败走 Kotlin 的抛异常语义 → "[ERROR, failed to read file: name]"

use std::path::{Path, PathBuf};

use lw_ai::ui::part::UIMessagePart;
use lw_ai::ui::UIMessage;
use quick_xml::events::Event;
use quick_xml::Reader;

// ---------------------------------------------------------------------------
// url → 本地文件（Kotlin FileUtils.urlToFile 的桌面版：file:// URL / 绝对路径）
// ---------------------------------------------------------------------------

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `FileUtils.urlToFile`：file:///C:/… 或 file:///a/b 或裸路径
pub fn url_to_file(url: &str) -> Option<PathBuf> {
    let p = match url.strip_prefix("file://") {
        Some(rest) => {
            // file:///C:/x → C:/x：仅当三斜杠形式后面是「盘符:」时去掉前导斜杠
            let rest = percent_decode(rest);
            let chars: Vec<char> = rest.chars().take(3).collect();
            if chars.len() == 3
                && chars[0] == '/'
                && chars[1].is_ascii_alphabetic()
                && chars[2] == ':'
            {
                PathBuf::from(&rest[1..])
            } else {
                PathBuf::from(rest)
            }
        }
        None => PathBuf::from(percent_decode(url)),
    };
    (!p.as_os_str().is_empty()).then_some(p)
}

// ---------------------------------------------------------------------------
// 快速 XML 游标（对应 XmlPullParser 的 next()/depth() 语义）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Start { name: String, attrs: Vec<(String, String)>, depth: usize },
    End { name: String, depth: usize },
    /// 自闭合标签：单个事件，无对应 End
    Empty { name: String, attrs: Vec<(String, String)>, depth: usize },
    Text(String),
}

struct Cx<'a> {
    r: Reader<&'a [u8]>,
    depth: usize,
    err: Option<String>,
    /// read_text_run 回退的下一个事件
    pending: Option<Tok>,
}

fn name_of(e: &quick_xml::events::BytesStart<'_>) -> String {
    String::from_utf8_lossy(e.local_name().as_ref()).into_owned()
}

fn attrs_of(e: &quick_xml::events::BytesStart<'_>) -> Vec<(String, String)> {
    e.attributes()
        .filter_map(|a| a.ok())
        .map(|a| {
            (
                String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned(),
                String::from_utf8_lossy(&a.value).into_owned(),
            )
        })
        .collect()
}

impl<'a> Cx<'a> {
    fn new(xml: &'a [u8]) -> Self {
        let mut r = Reader::from_reader(xml);
        // 宽松的 HTML-ish 输入（EPUB）：不校验闭合标签配对
        r.config_mut().check_end_names = false;
        Self {
            r,
            depth: 0,
            err: None,
            pending: None,
        }
    }

    fn next(&mut self) -> Option<Tok> {
        if let Some(tok) = self.pending.take() {
            return Some(tok);
        }
        loop {
            if self.err.is_some() {
                return None;
            }
            match self.r.read_event() {
                Ok(Event::Start(e)) => {
                    let name = name_of(&e);
                    let attrs = attrs_of(&e);
                    self.depth += 1;
                    return Some(Tok::Start {
                        name,
                        attrs,
                        depth: self.depth,
                    });
                }
                Ok(Event::Empty(e)) => {
                    let name = name_of(&e);
                    let attrs = attrs_of(&e);
                    return Some(Tok::Empty {
                        name,
                        attrs,
                        depth: self.depth + 1,
                    });
                }
                Ok(Event::End(e)) => {
                    let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                    let d = self.depth;
                    self.depth = self.depth.saturating_sub(1);
                    return Some(Tok::End { name, depth: d });
                }
                Ok(Event::Text(t)) => {
                    let raw = String::from_utf8_lossy(t.as_ref()).into_owned();
                    return Some(Tok::Text(decode_entities(&raw)));
                }
                Ok(Event::CData(t)) => {
                    let raw = String::from_utf8_lossy(t.as_ref()).into_owned();
                    return Some(Tok::Text(raw));
                }
                // 实体引用（&amp; / &#x4E2D;）：quick-xml 用它把文本切成多段，事件内容不含 &; 包裹，
                // 补全后解码并入 Text
                Ok(Event::GeneralRef(t)) => {
                    let raw = String::from_utf8_lossy(t.as_ref()).into_owned();
                    return Some(Tok::Text(decode_entities(&format!("&{raw};"))));
                }
                Ok(Event::Eof) => return None,
                // Decl/Comment/PI 等：XmlPullParser 默认不产事件，跳过
                Ok(_) => continue,
                Err(e) => {
                    self.err = Some(e.to_string());
                    return None;
                }
            }
        }
    }

    /// 消费一段连续 Text（实体引用会把文本切碎），非 Text 事件回退给 pending
    fn read_text_run(&mut self) -> String {
        let mut out = String::new();
        loop {
            match self.next() {
                Some(Tok::Text(t)) => out.push_str(&t),
                other => {
                    self.pending = other;
                    break;
                }
            }
        }
        out
    }

    /// 游标是否停在错误上（对应 XmlPullParser 抛异常被外层 catch 成 "Error parsing …: msg"）
    fn failed(&self) -> Option<&str> {
        self.err.as_deref()
    }
}

/// XmlPullParser 会自动解实体；手写一份覆盖常见集 + 数字引用
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '&' {
            out.push(c);
            continue;
        }
        let mut ent = String::new();
        let mut terminated = false;
        while let Some(&n) = chars.peek() {
            if n == ';' {
                chars.next();
                terminated = true;
                break;
            }
            ent.push(n);
            chars.next();
            if ent.len() > 8 {
                break;
            }
        }
        if !terminated {
            // 行尾裸 &：原样保留
            out.push('&');
            out.push_str(&ent);
            continue;
        }
        let named = match ent.as_str() {
            "amp" => Some("&"),
            "lt" => Some("<"),
            "gt" => Some(">"),
            "quot" => Some("\""),
            "apos" => Some("'"),
            "nbsp" => Some("\u{a0}"),
            _ => None,
        };
        if let Some(t) = named {
            out.push_str(t);
            continue;
        }
        if let Some(rest) = ent.strip_prefix('#') {
            let code = if let Some(hex) = rest.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()
            } else {
                rest.parse::<u32>().ok()
            };
            if let Some(ch) = code.and_then(char::from_u32) {
                out.push(ch);
                continue;
            }
        }
        // 未知实体：按原文保留
        out.push('&');
        out.push_str(&ent);
        out.push(';');
    }
    out
}

fn attr<'c>(tok: &'c Tok, key: &str) -> Option<&'c str> {
    match tok {
        Tok::Start { attrs, .. } | Tok::Empty { attrs, .. } => attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// DOCX（word/document.xml → markdown）
// ---------------------------------------------------------------------------

pub fn parse_docx(file: &Path) -> String {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) => return format!("Error parsing DOCX file: {e}"),
    };
    let mut zip = match zip::ZipArchive::new(std::io::Cursor::new(&bytes)) {
        Ok(z) => z,
        Err(e) => return format!("Error parsing DOCX file: {e}"),
    };
    let xml = match zip.by_name("word/document.xml") {
        Ok(mut f) => {
            let mut buf = Vec::new();
            match std::io::Read::read_to_end(&mut f, &mut buf) {
                Ok(_) => buf,
                Err(e) => return format!("Error parsing DOCX file: {e}"),
            }
        }
        Err(_) => return "Unable to find document content in DOCX file".into(),
    };
    parse_docx_xml(&xml)
}

fn parse_docx_xml(xml: &[u8]) -> String {
    let mut cx = Cx::new(xml);
    let mut result = String::new();
    let mut in_body = false;
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } => {
                if name == "body" {
                    in_body = true;
                } else if in_body && name == "p" {
                    let d = tok_start_depth(&tok);
                    result.push_str(&process_paragraph(&mut cx, d));
                } else if in_body && name == "tbl" {
                    let d = tok_start_depth(&tok);
                    result.push_str(&process_table(&mut cx, d));
                }
            }
            Tok::End { name, .. } if name == "body" => in_body = false,
            _ => {}
        }
    }
    if let Some(e) = cx.failed() {
        return format!("Error parsing document XML: {e}");
    }
    result.trim().to_string()
}

fn tok_start_depth(tok: &Tok) -> usize {
    match tok {
        Tok::Start { depth, .. } | Tok::Empty { depth, .. } => *depth,
        Tok::End { depth, .. } => *depth,
        Tok::Text(_) => 0,
    }
}

/// 消费到与之配对的 `p` End；返回该段落的 markdown 文本（可为空）
fn process_paragraph(cx: &mut Cx<'_>, start_depth: usize) -> String {
    let mut content = String::new();
    let mut list: Option<(usize, bool, i32)> = None; // (level, numbered, number=1)
    let mut heading = 0usize;
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "r" => {
                let d = tok_start_depth(&tok);
                content.push_str(&extract_run(cx, d));
            }
            Tok::Start { name, .. } if name == "pPr" => {
                let d = tok_start_depth(&tok);
                let (l, h) = extract_paragraph_properties(cx, d);
                list = l;
                heading = h;
            }
            Tok::End { name, depth } if name == "p" && *depth == start_depth => break,
            _ => {}
        }
    }
    let text = content.trim();
    if text.is_empty() {
        return String::new();
    }
    match (list, heading) {
        (Some((level, numbered, number)), _) => {
            let indent = "  ".repeat(level);
            let marker = if numbered {
                format!("{number}. ")
            } else {
                "- ".into()
            };
            format!("{indent}{marker}{text}\n")
        }
        (_, h) if h > 0 => {
            format!("{} {text}\n\n", "#".repeat(h))
        }
        _ => format!("{text}\n\n"),
    }
}

fn extract_run(cx: &mut Cx<'_>, start_depth: usize) -> String {
    let mut out = String::new();
    let mut bold = false;
    let mut italic = false;
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "rPr" => {
                let d = tok_start_depth(&tok);
                let (b, i) = extract_formatting(cx, d);
                bold = b;
                italic = i;
            }
            Tok::Start { name, .. } if name == "t" => {
                let text = cx.read_text_run();
                if !text.is_empty() {
                    let wrapped = match (bold, italic) {
                        (true, true) => format!("***{text}***"),
                        (true, false) => format!("**{text}**"),
                        (false, true) => format!("*{text}*"),
                        _ => text,
                    };
                    out.push_str(&wrapped);
                }
            }
            Tok::End { name, depth } if name == "r" && *depth == start_depth => break,
            _ => {}
        }
    }
    out
}

fn extract_formatting(cx: &mut Cx<'_>, start_depth: usize) -> (bool, bool) {
    let mut bold = false;
    let mut italic = false;
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "b" => bold = true,
            Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "i" => italic = true,
            Tok::End { name, depth } if name == "rPr" && *depth == start_depth => break,
            _ => {}
        }
    }
    (bold, italic)
}

/// (listInfo, headingLevel)；listInfo = (level, isNumbered, number=1)
fn extract_paragraph_properties(
    cx: &mut Cx<'_>,
    start_depth: usize,
) -> (Option<(usize, bool, i32)>, usize) {
    let mut list_level = 0usize;
    let mut is_numbered = false;
    let mut heading = 0usize;
    while let Some(tok) = cx.next() {
        match &tok {
            // 自闭合标签（<w:pStyle .../>）对应 Tok::Empty：XmlPullParser 侧同 START_TAG
            Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "pStyle" => {
                if let Some(v) = attr(&tok, "val") {
                    if v.starts_with("Heading") || v.starts_with("heading") {
                        heading = v
                            .chars()
                            .next_back()
                            .and_then(|c| c.to_digit(10))
                            .unwrap_or(1) as usize;
                    }
                }
            }
            Tok::Start { name, .. } if name == "numPr" => {
                let d = tok_start_depth(&tok);
                while let Some(t) = cx.next() {
                    match &t {
                        Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "ilvl" => {
                            list_level = attr(&t, "val").and_then(|v| v.parse().ok()).unwrap_or(0);
                        }
                        // Kotlin: isNumbered = getAttributeValue("val") != null
                        Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "numId" => {
                            is_numbered = attr(&t, "val").is_some();
                        }
                        Tok::End { name, depth } if name == "numPr" && *depth == d => break,
                        _ => {}
                    }
                }
            }
            Tok::End { name, depth } if name == "pPr" && *depth == start_depth => break,
            _ => {}
        }
    }
    let list = if list_level > 0 || is_numbered {
        Some((list_level, is_numbered, 1))
    } else {
        None
    };
    (list, heading)
}

/// 消费到配对的 `tbl` End；返回 markdown 表
fn process_table(cx: &mut Cx<'_>, start_depth: usize) -> String {
    let mut rows: Vec<Vec<String>> = Vec::new();
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "tr" => {
                let d = tok_start_depth(&tok);
                let cells = extract_table_row(cx, d);
                if !cells.is_empty() {
                    rows.push(cells);
                }
            }
            Tok::End { name, depth } if name == "tbl" && *depth == start_depth => break,
            _ => {}
        }
    }
    let mut out = String::new();
    if !rows.is_empty() {
        let max_cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        for (index, row) in rows.iter().enumerate() {
            out.push_str("| ");
            for col in 0..max_cols {
                let cell = row.get(col).map(|s| s.as_str()).unwrap_or("");
                out.push_str(&format!("{cell} | "));
            }
            out.push('\n');
            if index == 0 {
                out.push_str("| ");
                for _ in 0..max_cols {
                    out.push_str("--- | ");
                }
                out.push('\n');
            }
        }
    }
    out.push('\n');
    out
}

fn extract_table_row(cx: &mut Cx<'_>, start_depth: usize) -> Vec<String> {
    let mut cells = Vec::new();
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "tc" => {
                let d = tok_start_depth(&tok);
                cells.push(extract_cell_text(cx, d));
            }
            Tok::End { name, depth } if name == "tr" && *depth == start_depth => break,
            _ => {}
        }
    }
    cells
}

fn extract_cell_text(cx: &mut Cx<'_>, start_depth: usize) -> String {
    let mut result = String::new();
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "p" => {
                let d = tok_start_depth(&tok);
                let p = extract_cell_paragraph(cx, d);
                if !p.trim().is_empty() {
                    if !result.is_empty() {
                        result.push(' ');
                    }
                    result.push_str(&p);
                }
            }
            Tok::End { name, depth } if name == "tc" && *depth == start_depth => break,
            _ => {}
        }
    }
    result.trim().to_string()
}

fn extract_cell_paragraph(cx: &mut Cx<'_>, start_depth: usize) -> String {
    let mut result = String::new();
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "r" => {
                let d = tok_start_depth(&tok);
                result.push_str(&extract_run(cx, d));
            }
            Tok::End { name, depth } if name == "p" && *depth == start_depth => break,
            _ => {}
        }
    }
    result.trim().to_string()
}

// ---------------------------------------------------------------------------
// PPTX（ppt/slides/slideN.xml → "## Slide N" + markdown）
// ---------------------------------------------------------------------------

pub fn parse_pptx(file: &Path) -> String {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) => return format!("Error parsing PPTX file: {e}"),
    };
    let mut zip = match zip::ZipArchive::new(std::io::Cursor::new(&bytes)) {
        Ok(z) => z,
        Err(e) => return format!("Error parsing PPTX file: {e}"),
    };
    // 收集 slide 条目名并按 N 排序
    let mut slides: Vec<(u32, String)> = Vec::new();
    for i in 0..zip.len() {
        let name = zip
            .by_index(i)
            .map(|e| e.name().to_string())
            .unwrap_or_default();
        if let Some(rest) = name.strip_prefix("ppt/slides/slide") {
            if let Some(num) = rest.strip_suffix(".xml") {
                if let Ok(n) = num.parse::<u32>() {
                    slides.push((n, name));
                }
            }
        }
    }
    slides.sort_by_key(|(n, _)| *n);
    if slides.is_empty() {
        return "No slides found in PPTX file".into();
    }
    let mut out = String::new();
    for (index, name) in slides.iter().map(|(_, n)| n).enumerate() {
        let slide_number = index + 1;
        let content = {
            let mut buf = Vec::new();
            if let Ok(mut f) = zip.by_name(name) {
                std::io::Read::read_to_end(&mut f, &mut buf).ok();
            }
            parse_slide_xml(&buf)
        };
        // 先读 notes，再读 slide：zip 借用链保持单次可变借用
        let notes = {
            let mut buf = Vec::new();
            let notes_name = format!("ppt/notesSlides/notesSlide{slide_number}.xml");
            if let Ok(mut f) = zip.by_name(&notes_name) {
                std::io::Read::read_to_end(&mut f, &mut buf).ok();
            }
            parse_notes_xml(&buf)
        };
        out.push_str(&format!("## Slide {slide_number}\n\n{content}"));
        if !notes.trim().is_empty() {
            out.push_str("\n### Speaker Notes\n\n");
            out.push_str(&notes);
        }
        out.push('\n');
    }
    out.trim().to_string()
}

fn parse_slide_xml(xml: &[u8]) -> String {
    let mut cx = Cx::new(xml);
    let mut result = String::new();
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "sp" => {
                let d = tok_start_depth(&tok);
                process_shape(&mut cx, d, &mut result);
            }
            Tok::Start { name, .. } if name == "graphicFrame" => {
                let d = tok_start_depth(&tok);
                process_graphic_frame(&mut cx, d, &mut result);
            }
            _ => {}
        }
    }
    result
}

fn process_shape(cx: &mut Cx<'_>, start_depth: usize, result: &mut String) {
    let mut text_content = String::new();
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "p" => {
                let d = tok_start_depth(&tok);
                process_slide_paragraph(cx, d, &mut text_content);
            }
            Tok::End { name, depth } if name == "sp" && *depth == start_depth => break,
            _ => {}
        }
    }
    let text = text_content.trim();
    if !text.is_empty() {
        result.push_str(text);
        result.push_str("\n\n");
    }
}

fn process_slide_paragraph(cx: &mut Cx<'_>, start_depth: usize, result: &mut String) {
    let mut paragraph_text = String::new();
    let mut has_bullet = false;
    let mut bullet_level = 0usize;
    let mut is_numbered = false;
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "pPr" => {
                let d = tok_start_depth(&tok);
                let (b, l, n) = extract_bullet_info(cx, d);
                has_bullet = b;
                bullet_level = l;
                is_numbered = n;
            }
            Tok::Start { name, .. } if name == "r" => {
                let d = tok_start_depth(&tok);
                extract_slide_run(cx, d, &mut paragraph_text);
            }
            Tok::End { name, depth } if name == "p" && *depth == start_depth => break,
            _ => {}
        }
    }
    let text = paragraph_text.trim();
    if !text.is_empty() {
        if has_bullet {
            let indent = "  ".repeat(bullet_level);
            let marker = if is_numbered { "1. " } else { "- " };
            result.push_str(&format!("{indent}{marker}{text}\n"));
        } else {
            result.push_str(&format!("{text}\n"));
        }
    }
}

fn extract_bullet_info(cx: &mut Cx<'_>, start_depth: usize) -> (bool, usize, bool) {
    let mut has_bullet = false;
    let mut level = 0usize;
    let mut is_numbered = false;
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "buChar" => {
                has_bullet = true;
                is_numbered = false;
            }
            Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "buAutoNum" => {
                has_bullet = true;
                is_numbered = true;
            }
            Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "lvl" => {
                if let Some(v) = attr(&tok, "val") {
                    level = v.parse().unwrap_or(0);
                }
            }
            Tok::End { name, depth } if name == "pPr" && *depth == start_depth => break,
            _ => {}
        }
    }
    (has_bullet, level, is_numbered)
}

fn extract_slide_run(cx: &mut Cx<'_>, start_depth: usize, result: &mut String) {
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "t" => {
                result.push_str(&cx.read_text_run());
            }
            Tok::End { name, depth } if name == "r" && *depth == start_depth => break,
            _ => {}
        }
    }
}

fn process_graphic_frame(cx: &mut Cx<'_>, start_depth: usize, result: &mut String) {
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "tbl" => {
                let d = tok_start_depth(&tok);
                result.push_str(&process_table(cx, d));
            }
            Tok::End { name, depth } if name == "graphicFrame" && *depth == start_depth => break,
            _ => {}
        }
    }
}

fn parse_notes_xml(xml: &[u8]) -> String {
    let mut cx = Cx::new(xml);
    let mut result = String::new();
    while let Some(tok) = cx.next() {
        let is_sp = matches!(&tok, Tok::Start { name, .. } if name == "sp");
        if is_sp {
            let d = tok_start_depth(&tok);
            if is_notes_text_shape(&mut cx, d) {
                extract_shape_text(&mut cx, d, &mut result);
            }
        }
    }
    result.trim().to_string()
}

/// Kotlin 同款扫描：找 ph[type=body]；越过本 sp 的 End 则 false（注意会消费事件）
fn is_notes_text_shape(cx: &mut Cx<'_>, sp_depth: usize) -> bool {
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "ph" => {
                return attr(&tok, "type") == Some("body")
            }
            Tok::End { depth, .. } if *depth <= sp_depth => return false,
            _ => {}
        }
    }
    false
}

fn extract_shape_text(cx: &mut Cx<'_>, sp_depth: usize, result: &mut String) {
    // is_notes_text_shape 停在 sp 内部；这个 sp 的配对 End 事件 depth 与其 Start 相同
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } if name == "t" => {
                result.push_str(&cx.read_text_run());
            }
            Tok::End { name, depth } if name == "sp" && *depth == sp_depth => break,
            Tok::End { name, .. } if name == "p" => result.push('\n'),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// EPUB（OPF spine 顺序 → XHTML → markdown）
// ---------------------------------------------------------------------------

pub fn parse_epub(file: &Path) -> String {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) => return format!("Error parsing EPUB file: {e}"),
    };
    let mut zip = match zip::ZipArchive::new(std::io::Cursor::new(&bytes)) {
        Ok(z) => z,
        Err(e) => return format!("Error parsing EPUB file: {e}"),
    };
    let opf_path = match zip.by_name("META-INF/container.xml") {
        Ok(mut f) => {
            let mut buf = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut buf).ok();
            find_opf_path(&buf)
        }
        Err(_) => None,
    };
    let Some(opf_path) = opf_path else {
        return "Unable to find OPF file in EPUB".into();
    };
    let opf_dir = match opf_path.rfind('/') {
        Some(i) if i > 0 => opf_path[..i].to_string(),
        _ => String::new(),
    };
    let buf = {
        let mut buf = Vec::new();
        let mut f = match zip.by_name(&opf_path) {
            Ok(f) => f,
            Err(_) => return "Unable to read OPF file in EPUB".into(),
        };
        std::io::Read::read_to_end(&mut f, &mut buf).ok();
        buf
    };
    let (manifest, spine) = parse_opf(&buf);

    let mut result = String::new();
    for id in spine {
        let Some(item) = manifest.get(&id) else { continue };
        if !item.media_type.contains("html") {
            continue;
        }
        let item_path = if opf_dir.is_empty() {
            item.href.clone()
        } else {
            format!("{opf_dir}/{}", item.href)
        };
        let mut buf = Vec::new();
        if let Ok(mut f) = zip.by_name(&item_path) {
            std::io::Read::read_to_end(&mut f, &mut buf).ok();
            let content = parse_xhtml(&buf);
            if !content.trim().is_empty() {
                result.push_str(&content);
                result.push_str("\n\n");
            }
        }
    }
    let trimmed = result.trim();
    if trimmed.is_empty() {
        return "No readable content found in EPUB file".into();
    }
    trimmed.to_string()
}

struct EpubItem {
    href: String,
    media_type: String,
}

fn find_opf_path(xml: &[u8]) -> Option<String> {
    let mut cx = Cx::new(xml);
    while let Some(tok) = cx.next() {
        if matches!(&tok, Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "rootfile") {
            return attr(&tok, "full-path").map(String::from);
        }
    }
    None
}

fn parse_opf(xml: &[u8]) -> (std::collections::HashMap<String, EpubItem>, Vec<String>) {
    let mut manifest = std::collections::HashMap::new();
    let mut spine = Vec::new();
    let mut cx = Cx::new(xml);
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "item" => {
                let id = attr(&tok, "id").unwrap_or_default();
                if !id.is_empty() {
                    manifest.insert(
                        id.to_string(),
                        EpubItem {
                            href: attr(&tok, "href").unwrap_or_default().to_string(),
                            media_type: attr(&tok, "media-type").unwrap_or_default().to_string(),
                        },
                    );
                }
            }
            Tok::Start { name, .. } | Tok::Empty { name, .. } if name == "itemref" => {
                let idref = attr(&tok, "idref").unwrap_or_default();
                if !idref.is_empty() {
                    spine.push(idref.to_string());
                }
            }
            _ => {}
        }
    }
    (manifest, spine)
}

/// XHTML → markdown（Kotlin 版是逐事件 if/else 的状态机，这里 1:1 移植）
fn parse_xhtml(xml: &[u8]) -> String {
    let mut cx = Cx::new(xml);
    let mut result = String::new();
    let mut stack: Vec<String> = Vec::new();
    let mut in_body = false;
    let mut list_counter = 0i32;
    while let Some(tok) = cx.next() {
        match &tok {
            Tok::Start { name, .. } | Tok::Empty { name, .. } => {
                let tag = name.to_lowercase();
                let is_empty = matches!(&tok, Tok::Empty { .. });
                if !is_empty {
                    stack.push(tag.clone());
                }
                match tag.as_str() {
                    "body" => in_body = true,
                    "ol" => list_counter = 0,
                    "li" => {
                        let parent = if stack.len() >= 2 {
                            Some(stack[stack.len() - 2].as_str())
                        } else {
                            None
                        };
                        if parent == Some("ol") {
                            list_counter += 1;
                            result.push_str(&format!("{list_counter}. "));
                        } else {
                            result.push_str("- ");
                        }
                    }
                    "br" => result.push('\n'),
                    "img" => {
                        if in_body {
                            if let Some(alt) = attr(&tok, "alt") {
                                if !alt.trim().is_empty() {
                                    result.push_str(&format!("[image: {alt}]"));
                                }
                            }
                        }
                    }
                    h @ ("h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
                        if in_body {
                            let level: usize = h[1..].parse().unwrap_or(1);
                            result.push_str(&format!("{} ", "#".repeat(level)));
                        }
                    }
                    "strong" | "b" => {
                        if in_body {
                            result.push_str("**");
                        }
                    }
                    "em" | "i" => {
                        if in_body {
                            result.push('*');
                        }
                    }
                    "hr" => {
                        if in_body {
                            result.push_str("\n---\n");
                        }
                    }
                    "blockquote" => {
                        if in_body {
                            result.push_str("> ");
                        }
                    }
                    _ => {}
                }
            }
            Tok::Text(text) => {
                if in_body {
                    // Kotlin：\n/\r → 空格后，\s+ 连续空白压成单个空格（保留首尾空格，非空白才 append）
                    let mut collapsed = String::with_capacity(text.len());
                    let mut last_ws = false;
                    for c in text.chars() {
                        if c.is_whitespace() {
                            if !last_ws {
                                collapsed.push(' ');
                            }
                            last_ws = true;
                        } else {
                            collapsed.push(c);
                            last_ws = false;
                        }
                    }
                    if !collapsed.trim().is_empty() {
                        result.push_str(&collapsed);
                    }
                }
            }
            Tok::End { name, .. } => {
                let tag = name.to_lowercase();
                if !stack.is_empty() {
                    stack.pop();
                }
                match tag.as_str() {
                    "body" => in_body = false,
                    "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        if in_body {
                            result.push_str("\n\n");
                        }
                    }
                    "li" | "ul" | "ol" => {
                        if in_body {
                            result.push('\n');
                        }
                    }
                    "strong" | "b" => {
                        if in_body {
                            result.push_str("**");
                        }
                    }
                    "em" | "i" => {
                        if in_body {
                            result.push('*');
                        }
                    }
                    "blockquote" => {
                        if in_body {
                            result.push('\n');
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // 3+ 连续换行压成 2
    let mut out = String::with_capacity(result.len());
    let mut nl = 0usize;
    for c in result.chars() {
        if c == '\n' {
            nl += 1;
        } else {
            if nl >= 3 {
                out.push_str("\n\n");
            } else {
                for _ in 0..nl {
                    out.push('\n');
                }
            }
            nl = 0;
            out.push(c);
        }
    }
    out.trim().to_string()
}

// ---------------------------------------------------------------------------
// PDF + DocumentAsPrompt 顶层
// ---------------------------------------------------------------------------

pub fn parse_pdf(file: &Path) -> anyhow::Result<String> {
    let bytes = std::fs::read(file)?;
    pdf_extract::extract_text_from_mem(&bytes).map_err(|e| anyhow::anyhow!("{e}"))
}

/// `DocumentAsPromptTransformer.readDocumentContent`
pub fn read_document_content(url: &str, file_name: &str, mime: &str) -> String {
    let Some(path) = url_to_file(url) else {
        return format!("[ERROR, invalid file uri: {file_name}]");
    };
    if !path.is_file() {
        return format!("[ERROR, file not found: {file_name}]");
    }
    match mime {
        "application/pdf" => match parse_pdf(&path) {
            Ok(t) => t,
            Err(_) => format!("[ERROR, failed to read file: {file_name}]"),
        },
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            parse_docx(&path)
        }
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => {
            parse_pptx(&path)
        }
        "application/epub+zip" => parse_epub(&path),
        _ => std::fs::read_to_string(&path)
            .unwrap_or_else(|_| format!("[ERROR, failed to read file: {file_name}]")),
    }
}

/// `DocumentAsPromptTransformer.transform`：对请求消息副本，把 Document part 转成
/// `<UploadFile>` 文本并插到 parts 头部（每个 document 一次 add(0) → 多个文档逆序）。
pub fn apply_document_as_prompt(messages: &mut [UIMessage]) {
    for message in messages.iter_mut() {
        let documents: Vec<(String, String, String)> = message
            .parts
            .iter()
            .filter_map(|p| match p {
                UIMessagePart::Document {
                    url, file_name, mime, ..
                } => Some((url.clone(), file_name.clone(), mime.clone())),
                _ => None,
            })
            .collect();
        if documents.is_empty() {
            continue;
        }
        for (url, file_name, mime) in documents {
            let content = read_document_content(&url, &file_name, &mime);
            let path_attr = url_to_file(&url)
                .filter(|p| p.is_file())
                .map(|p| format!(" path=\"{}\"", p.display()))
                .unwrap_or_default();
            let prompt = format!(
                "<UploadFile name=\"{file_name}\"{path_attr}>\n```\n{content}\n```\n</UploadFile>"
            );
            message.parts.insert(0, UIMessagePart::text(prompt));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_ai::ui::MessageRole;
    use std::io::Write;
    use zip::write::FileOptions;

    /// 在临时目录里现造一个 zip fixture 文件，返回路径
    fn temp_zip(name: &str, entries: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join("lw-document-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}-{:x}.zip", name, rand_suffix()));
        let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let opts: FileOptions<()> = Default::default();
        for (entry, content) in entries {
            w.start_file(*entry, opts).unwrap();
            w.write_all(content.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        path
    }

    fn rand_suffix() -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        std::thread::current().name().hash(&mut h);
        // 测试进程内多次调用：混入计数器保证唯一
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed).hash(&mut h);
        h.finish()
    }

    // ------------------------------------------------------------------ url

    #[test]
    fn url_to_file_forms() {
        let p = url_to_file("file:///C:/Users/x/My%20File.docx").unwrap();
        assert_eq!(p, PathBuf::from("C:/Users/x/My File.docx"));
        let p = url_to_file("file:///a/b/c.txt").unwrap();
        assert_eq!(p, PathBuf::from("/a/b/c.txt"));
        assert!(url_to_file("").is_none());
    }

    // ------------------------------------------------------------------ docx

    #[test]
    fn docx_paragraph_heading_list_bold_table() {
        let doc = r#"<?xml version="1.0"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Hello world</w:t></w:r></w:p>
    <w:p>
      <w:pPr><w:pStyle w:val="Heading2"/></w:pPr>
      <w:r><w:t>Title</w:t></w:r>
    </w:p>
    <w:p>
      <w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="7"/></w:numPr></w:pPr>
      <w:r><w:t>numbered</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:rPr><w:b/><w:i/></w:rPr><w:t>both</w:t></w:r><w:r><w:t> plain</w:t></w:r></w:p>
    <w:tbl>
      <w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc>
          <w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr>
      <w:tr><w:tc><w:p><w:r><w:t>c</w:t></w:r></w:p></w:tc>
          <w:tc><w:p><w:r><w:t>d</w:t></w:r></w:p></w:tc></w:tr>
    </w:tbl>
    <w:p><w:r><w:t>a &amp; b &#x4E2D;</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let path = temp_zip("docx", &[("word/document.xml", doc)]);
        let out = parse_docx(&path);
        assert!(out.starts_with("Hello world\n\n"), "{out}");
        assert!(out.contains("## Title\n\n"), "{out}");
        assert!(out.contains("  1. numbered\n"), "{out}");
        assert!(out.contains("***both*** plain\n\n"), "{out}");
        assert!(out.contains("| a | b | "), "{out}");
        assert!(out.contains("--- | --- | "), "{out}");
        assert!(out.contains("a & b 中"), "{out}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn docx_missing_entry() {
        let path = temp_zip("docx_empty", &[("mimetype", "application/vnd.openxmlformats-officedocument.wordprocessingml.document")]);
        let out = parse_docx(&path);
        assert_eq!(out, "Unable to find document content in DOCX file");
        let _ = std::fs::remove_file(&path);
    }

    // ------------------------------------------------------------------ pptx

    #[test]
    fn pptx_slides_bullets_notes() {
        // 多段 shape：首段缩进被 processShape 的整体 trim 吃掉（Kotlin 同款行为），
        // 第二段的缩进才能体现 lvl
        let slide1 = r#"<?xml version="1.0"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sp>
    <p:txBody>
      <a:p xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
        <a:pPr><a:buChar char="•"/><a:lvl val="2"/></a:pPr>
        <a:r><a:t>Bullet item</a:t></a:r>
      </a:p>
      <a:p xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
        <a:pPr><a:buAutoNum type="arabicPeriod"/><a:lvl val="1"/></a:pPr>
        <a:r><a:t>Numbered sub item</a:t></a:r>
      </a:p>
    </p:txBody>
  </p:sp>
  <p:graphicFrame>
    <a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData>
      <a:tbl>
        <a:tr><a:tc><a:txBody><a:p><a:r><a:t>x1</a:t></a:r></a:p></a:txBody></a:tc>
            <a:tc><a:txBody><a:p><a:r><a:t>y1</a:t></a:r></a:p></a:txBody></a:tc></a:tr>
      </a:tbl>
    </a:graphicData></a:graphic>
  </p:graphicFrame>
</p:presentation>"#;
        // slide2 故意在 zip 里先写：验证按 N 排序
        let slide2 = r#"<?xml version="1.0"?>
<p:presentation><p:sp><p:txBody><p:p><a:p xmlns:a="ns"><a:r><a:t>Slide two text</a:t></a:r></a:p></p:p></p:txBody></p:sp></p:presentation>"#;
        let notes2 = r#"<?xml version="1.0"?>
<p:presentation xmlns:p="ns">
  <p:sp><p:nvSpPr><p:nvPr><p:ph type="sldNum"/></p:nvPr></p:nvSpPr></p:sp>
  <p:sp><p:nvSpPr><p:nvPr><p:ph type="body"/></p:nvPr></p:nvSpPr>
    <p:txBody><a:p xmlns:a="ns"><a:r><a:t>Remember to breathe</a:t></a:r></a:p></p:txBody>
  </p:sp>
</p:presentation>"#;
        let path = temp_zip(
            "pptx",
            &[
                ("ppt/slides/slide2.xml", slide2),
                ("ppt/slides/slide1.xml", slide1),
                ("ppt/notesSlides/notesSlide2.xml", notes2),
            ],
        );
        let out = parse_pptx(&path);
        assert!(out.starts_with("## Slide 1\n\n"), "{out}");
        // 首段：trim 吃掉缩进 → 无缩进 bullet；次段：lvl=1 → 两级空格 + "1. "（buAutoNum）
        assert!(out.contains("- Bullet item\n  1. Numbered sub item\n"), "{out}");
        // 表格来自 graphicFrame
        assert!(out.contains("| x1 | y1 | "), "{out}");
        assert!(out.contains("## Slide 2\n\nSlide two text\n\n"), "{out}");
        assert!(out.contains("### Speaker Notes\n\nRemember to breathe"), "{out}");
        // notes 只属于 slide2：slide1 段里没 Notes 标题
        assert_eq!(out.matches("Speaker Notes").count(), 1, "{out}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn pptx_no_slides() {
        let path = temp_zip("pptx_empty", &[("[Content_Types].xml", "<xml/>")]);
        assert_eq!(parse_pptx(&path), "No slides found in PPTX file");
        let _ = std::fs::remove_file(&path);
    }

    // ------------------------------------------------------------------ epub

    #[test]
    fn epub_spine_order_and_markdown() {
        let container = r#"<?xml version="1.0"?>
<container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
        let opf = r#"<?xml version="1.0"?>
<package><manifest>
  <item id="s1" href="chapter1.xhtml" media-type="application/xhtml+xml"/>
  <item id="css" href="style.css" media-type="text/css"/>
  <item id="s2" href="chapter2.xhtml" media-type="application/xhtml+xml"/>
</manifest>
<spine><itemref idref="s2"/><itemref idref="css"/><itemref idref="s1"/></spine></package>"#;
        let ch1 = r#"<?xml version="1.0"?><html><body><h1>One</h1><p>first <b>bold</b> text</p><ol><li>alpha</li><li>beta</li></ol></body></html>"#;
        let ch2 = r#"<?xml version="1.0"?><html><body><p>second chapter</p><blockquote>quoted</blockquote><img alt="cover art"/></body></html>"#;
        let path = temp_zip(
            "epub",
            &[
                ("META-INF/container.xml", container),
                ("OEBPS/content.opf", opf),
                ("OEBPS/chapter1.xhtml", ch1),
                ("OEBPS/chapter2.xhtml", ch2),
            ],
        );
        let out = parse_epub(&path);
        // spine 顺序 s2 → s1（css 非 html 跳过）
        assert!(out.starts_with("second chapter"), "{out}");
        assert!(out.contains("# One"), "{out}");
        assert!(out.contains("first **bold** text"), "{out}");
        assert!(out.contains("1. alpha\n2. beta"), "{out}");
        assert!(out.contains("> quoted"), "{out}");
        assert!(out.contains("[image: cover art]"), "{out}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn epub_missing_container() {
        let path = temp_zip("epub_empty", &[("mimetype", "application/epub+zip")]);
        assert_eq!(parse_epub(&path), "Unable to find OPF file in EPUB");
        let _ = std::fs::remove_file(&path);
    }

    // ------------------------------------------------- read_document_content

    #[test]
    fn read_content_error_fallbacks() {
        let missing = "file:///C:/definitely/missing-file-xyz.docx";
        assert_eq!(
            read_document_content(missing, "x.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
            "[ERROR, file not found: x.docx]"
        );
        // 非 zip 内容的 docx：Kotlin 解析器内 catch → 内嵌 Error 字符串
        let dir = std::env::temp_dir().join("lw-document-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join(format!("bad-{:x}.pdf", rand_suffix()));
        std::fs::write(&bad, b"not a pdf").unwrap();
        let out = read_document_content(
            &to_file_url_local(&bad),
            "bad.pdf",
            "application/pdf",
        );
        assert_eq!(out, "[ERROR, failed to read file: bad.pdf]");
        // 其他 mime：readText 透传
        let txt = dir.join(format!("plain-{:x}.txt", rand_suffix()));
        std::fs::write(&txt, "plain text body").unwrap();
        assert_eq!(
            read_document_content(&to_file_url_local(&txt), "plain.txt", "text/plain"),
            "plain text body"
        );
        let _ = std::fs::remove_file(bad);
        let _ = std::fs::remove_file(txt);
    }

    fn to_file_url_local(path: &Path) -> String {
        let s = path.to_string_lossy().replace('\\', "/");
        if s.starts_with('/') {
            format!("file://{s}")
        } else {
            format!("file:///{s}")
        }
    }

    // ------------------------------------------------- apply_document_as_prompt

    #[test]
    fn apply_wraps_and_inserts_at_head_in_reverse() {
        let doc = r#"<?xml version="1.0"?>
<w:document><w:body><w:p><w:r><w:t>Doc A text</w:t></w:r></w:p></w:body></w:document>"#;
        let a = temp_zip("docA", &[("word/document.xml", doc)]);
        let b = temp_zip("docB", &[("word/document.xml", doc)]);
        let mut messages = vec![UIMessage::builder(MessageRole::User)
            .part(UIMessagePart::text("question"))
            .part(UIMessagePart::Document {
                url: to_file_url_local(&a),
                file_name: "a.docx".into(),
                mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document".into(),
                metadata: None,
            })
            .part(UIMessagePart::Document {
                url: to_file_url_local(&b),
                file_name: "b.docx".into(),
                mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document".into(),
                metadata: None,
            })
            .build()];
        apply_document_as_prompt(&mut messages);
        let parts = &messages[0].parts;
        // 两个 <UploadFile> 头插 → 后插入的 b 在最前（Kotlin add(0) 逆序语义）
        let UIMessagePart::Text { text: first, .. } = &parts[0] else { panic!("expected text head") };
        assert!(first.starts_with("<UploadFile name=\"b.docx\""), "{first}");
        assert!(first.contains("path=\""), "{first}");
        assert!(first.contains("Doc A text"), "{first}");
        assert!(first.ends_with("</UploadFile>"), "{first}");
        let UIMessagePart::Text { text: second, .. } = &parts[1] else { panic!("expected text") };
        assert!(second.starts_with("<UploadFile name=\"a.docx\""), "{second}");
        // 原始 part 顺序：text + 两个 Document 保留
        assert_eq!(parts.len(), 5);
        matches!(parts[4], UIMessagePart::Document { .. });
        let _ = std::fs::remove_file(a);
        let _ = std::fs::remove_file(b);
    }

    #[test]
    fn apply_noop_without_documents() {
        let mut messages = vec![user_msg_probe("hi")];
        let before = messages[0].parts.len();
        apply_document_as_prompt(&mut messages);
        assert_eq!(messages[0].parts.len(), before);
    }

    fn user_msg_probe(text: &str) -> UIMessage {
        UIMessage::builder(MessageRole::User)
            .part(UIMessagePart::text(text))
            .build()
    }
}
