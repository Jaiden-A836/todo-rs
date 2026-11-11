//! Load ingest sources: plain text/Markdown, or images when built with `ocr`.
//!
//! OCR uses the optional `tesseract` crate (system Tesseract + Leptonica). Checklist
//! parsing afterward is always [`crate::task::parse_ingest_text`].

use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::task;

/// Default Tesseract language pack.
pub const DEFAULT_OCR_LANG: &str = "eng";

/// Read `path` as UTF-8 text, or OCR it when the extension looks like an image.
pub fn load_source(path: &Path, ocr_lang: &str) -> Result<String> {
    if task::is_image_path(path) {
        ocr_image(path, ocr_lang)
    } else {
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
    }
}

#[cfg(feature = "ocr")]
fn tessdata_dir() -> Option<String> {
    if let Ok(p) = std::env::var("TESSDATA_PREFIX") {
        let p = p.trim_end_matches('/').to_string();
        if !p.is_empty() {
            return Some(p);
        }
    }
    for candidate in [
        "/opt/homebrew/share/tessdata",
        "/usr/local/share/tessdata",
        "/usr/share/tesseract-ocr/5/tessdata",
        "/usr/share/tesseract-ocr/4.00/tessdata",
        "/usr/share/tessdata",
    ] {
        if Path::new(candidate).is_dir() {
            return Some(candidate.to_string());
        }
    }
    None
}

/// OCR an image path. Requires the `ocr` feature and system Tesseract libraries.
pub fn ocr_image(path: &Path, lang: &str) -> Result<String> {
    if !path.is_file() {
        bail!("image not found: {}", path.display());
    }
    let lang = lang.trim();
    if lang.is_empty() {
        bail!("OCR language must not be empty (try --lang eng)");
    }

    #[cfg(not(feature = "ocr"))]
    {
        let _ = lang;
        bail!(
            "image ingest is disabled in this build. Rebuild with OCR enabled \
             (`./install.sh` or `cargo build --features ocr`) after installing \
             Tesseract, or pass a .txt / .md file instead"
        );
    }

    #[cfg(feature = "ocr")]
    {
        use tesseract::{PageSegMode, Tesseract};

        let filename = path
            .to_str()
            .with_context(|| format!("non-UTF8 image path {}", path.display()))?;
        let datapath = tessdata_dir();
        let mut tess = Tesseract::new(datapath.as_deref(), Some(lang)).with_context(|| {
            format!(
                "initializing tesseract (lang={lang}{}) — run `./install.sh` \
                 (or install tesseract + language data) and set TESSDATA_PREFIX if needed",
                datapath
                    .as_deref()
                    .map(|d| format!(", tessdata={d}"))
                    .unwrap_or_default()
            )
        })?;
        tess.set_page_seg_mode(PageSegMode::PsmSingleBlock);
        let mut tess = tess
            .set_image(filename)
            .with_context(|| format!("reading image {}", path.display()))?
            .recognize()
            .with_context(|| format!("recognizing text in {}", path.display()))?;
        let text = tess
            .get_text()
            .with_context(|| format!("extracting text from {}", path.display()))?;
        if text.trim().is_empty() {
            bail!(
                "tesseract produced no text from {} (try a clearer image or --lang)",
                path.display()
            );
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_source_reads_plain_text() {
        let dir = std::env::temp_dir().join(format!(
            "todo-rs-ingest-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("list.md");
        std::fs::write(&path, "- [ ] Milk\n").unwrap();
        let text = load_source(&path, DEFAULT_OCR_LANG).unwrap();
        assert!(text.contains("Milk"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ocr_missing_file_errors() {
        let err = ocr_image(Path::new("/no/such/shot.png"), "eng")
            .unwrap_err()
            .to_string();
        assert!(err.contains("not found"), "{err}");
    }
}
