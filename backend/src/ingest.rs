use std::io::{Cursor, Read};
use std::path::Path;

use anyhow::{Context, anyhow};

pub fn extract_text(filename: &str, bytes: &[u8]) -> anyhow::Result<String> {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".pdf") {
        pdf_extract::extract_text_from_mem(bytes).context("failed to parse pdf")
    } else if lower.ends_with(".docx") {
        extract_docx(bytes)
    } else {
        String::from_utf8(bytes.to_vec()).or_else(|_| Ok(String::from_utf8_lossy(bytes).into_owned()))
    }
}

fn extract_docx(bytes: &[u8]) -> anyhow::Result<String> {
    let cursor = Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).context("invalid docx")?;
    let mut file = archive
        .by_name("word/document.xml")
        .map_err(|_| anyhow!("docx missing word/document.xml"))?;
    let mut xml = String::new();
    file.read_to_string(&mut xml)?;
    Ok(strip_xml(&xml))
}

fn strip_xml(xml: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in xml.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn chunk_text(text: &str, size: usize, overlap: usize) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return vec![];
    }
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < words.len() {
        let end = (start + size).min(words.len());
        chunks.push(words[start..end].join(" "));
        if end == words.len() {
            break;
        }
        start = end.saturating_sub(overlap);
    }
    chunks
}

pub fn mime_for(filename: &str) -> &'static str {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".pdf") {
        "application/pdf"
    } else if lower.ends_with(".docx") {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    } else if lower.ends_with(".md") {
        "text/markdown"
    } else {
        "text/plain"
    }
}

pub fn safe_filename(name: &str) -> String {
    Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("upload.txt")
        .replace(['/', '\\'], "_")
}
