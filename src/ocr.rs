use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrBounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrCandidate {
    pub text: String,
    pub confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrLine {
    pub text: String,
    pub confidence: f64,
    #[serde(default)]
    pub margin: f64,
    #[serde(default)]
    pub alternatives: Vec<OcrCandidate>,
    pub bbox: OcrBounds,
    pub pixel_bbox: OcrBounds,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrResult {
    pub text: String,
    pub lines: Vec<OcrLine>,
    pub image_width: u32,
    pub image_height: u32,
    pub languages: Vec<String>,
    pub revision: i64,
    pub duration_ms: f64,
}

#[derive(Debug, Clone)]
pub struct OcrConfig {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub helper: PathBuf,
    pub cache_dir: PathBuf,
    pub timeout: Duration,
    pub min_confidence: f64,
    pub max_chars: usize,
}

impl OcrConfig {
    pub fn load() -> Self {
        let config_dir = crate::config::config_dir();
        let languages = crate::config::var("OCR_LANGS")
            .unwrap_or_else(|| "en-US,es-ES".into())
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        let helper = crate::config::var("OCR_BIN")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(".openbrowse/bin/openbrowse-ocr"))
            })
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|exe| exe.parent().map(|dir| dir.join("openbrowse-ocr")))
            })
            .unwrap_or_else(|| PathBuf::from("openbrowse-ocr"));
        let enabled = crate::config::flag("OCR", true);
        let min_confidence = crate::config::var("OCR_MIN_CONF")
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        Self {
            enabled,
            languages,
            helper,
            cache_dir: config_dir.join("browser").join("ocr"),
            timeout: Duration::from_secs(20),
            min_confidence,
            max_chars: 40_000,
        }
    }

    pub fn available(&self) -> bool {
        self.enabled && self.helper.is_file()
    }
}

pub async fn recognize(path: &Path, cfg: &OcrConfig) -> Result<OcrResult> {
    if !cfg.enabled {
        bail!("OCR is disabled");
    }
    if !cfg.helper.is_file() {
        bail!(
            "OCR helper not found at {}; run scripts/build-ocr.sh and install it, or set OPENBROWSE_OCR_BIN",
            cfg.helper.display()
        );
    }
    let bytes = tokio::fs::read(path)
        .await
        .with_context(|| format!("read image {}", path.display()))?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let cache = cfg.cache_dir.join(format!("{digest}.json"));
    if let Ok(text) = std::fs::read_to_string(&cache)
        && let Ok(result) = serde_json::from_str::<OcrResult>(&text)
    {
        return Ok(result);
    }

    let mut command = tokio::process::Command::new(&cfg.helper);
    command.arg(path);
    if !cfg.languages.is_empty() {
        command.arg("--languages").arg(cfg.languages.join(","));
    }
    let output = tokio::time::timeout(cfg.timeout, command.output())
        .await
        .context("OCR timed out")?
        .with_context(|| format!("spawn {}", cfg.helper.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("OCR failed: {}", stderr.trim());
    }
    let mut result: OcrResult = serde_json::from_slice(&output.stdout).context("parse OCR JSON")?;
    result
        .lines
        .retain(|line| line.confidence >= cfg.min_confidence);
    result.text = result
        .lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if result.text.chars().count() > cfg.max_chars {
        result.text = result.text.chars().take(cfg.max_chars).collect();
    }
    std::fs::create_dir_all(&cfg.cache_dir).ok();
    if let Ok(text) = serde_json::to_string_pretty(&result) {
        let _ = std::fs::write(&cache, text);
    }
    Ok(result)
}

pub async fn attach_to_screenshot(value: &mut Value, cfg: &OcrConfig) {
    if !cfg.enabled {
        return;
    }
    let Some(path) = value.get("path").and_then(Value::as_str).map(PathBuf::from) else {
        return;
    };
    match recognize(&path, cfg).await {
        Ok(result) => {
            if let Some(object) = value.as_object_mut() {
                object.insert("ocr_text".into(), Value::String(result.text.clone()));
                object.insert(
                    "ocr".into(),
                    serde_json::to_value(result).unwrap_or(Value::Null),
                );
            }
        }
        Err(error) => {
            if let Some(object) = value.as_object_mut() {
                object.insert("ocr_error".into(), Value::String(format!("{error:#}")));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_to_bilingual() {
        let cfg = OcrConfig::load();
        assert!(
            cfg.languages.contains(&"en-US".to_string())
                || std::env::var("PARITY_OCR_LANGS")
                    .or_else(|_| std::env::var("OPENBROWSE_OCR_LANGS"))
                    .is_ok()
        );
        assert!(
            cfg.languages.contains(&"es-ES".to_string())
                || std::env::var("PARITY_OCR_LANGS")
                    .or_else(|_| std::env::var("OPENBROWSE_OCR_LANGS"))
                    .is_ok()
        );
    }
}
