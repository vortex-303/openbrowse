//! One size cap for every image that goes to a model.
//!
//! Local image encoders need memory that grows with the picture: on gpubox, Basalt's Qwen3.8-27B encoder takes
//! ~1.0 GiB at 768 px, ~1.4 GiB at 2248x1588 and refused a Retina-sized capture at 1642 MiB ("no device memory for
//! the image encoder"). Screenshots, compare sheets, `Read` and pasted images all pass through [`fit_image`] /
//! [`fit_block`] so no single picture can do that. Files saved on disk keep their full size.

use image::{DynamicImage, ImageFormat};
use serde_json::Value;

/// Longest side sent to a model, in pixels.
pub const MAX_SIDE: u32 = 1568;
/// Most pixels sent to a model (about 1.2 MP, ~1.5k vision tokens).
pub const MAX_PIXELS: u64 = 1_200_000;

/// The factor (<= 1) that brings `w` x `h` inside both caps.
pub fn scale_for(w: u32, h: u32) -> f64 {
    if w == 0 || h == 0 {
        return 1.0;
    }
    let side = MAX_SIDE as f64 / w.max(h) as f64;
    let area = (MAX_PIXELS as f64 / (w as f64 * h as f64)).sqrt();
    side.min(area).min(1.0)
}

/// `img` scaled down to fit the caps (unchanged when it already fits).
pub fn fit_image(img: DynamicImage) -> DynamicImage {
    let (w, h) = (img.width(), img.height());
    let s = scale_for(w, h);
    if s >= 1.0 {
        return img;
    }
    let nw = ((w as f64 * s).floor() as u32).max(1);
    let nh = ((h as f64 * s).floor() as u32).max(1);
    img.resize_exact(nw, nh, image::imageops::FilterType::Triangle)
}

/// What [`fit_base64`] did to an image that was too big.
#[derive(Debug, Clone, PartialEq)]
pub struct Resized {
    pub data: String,
    pub mime: &'static str,
    pub from: (u32, u32),
    pub to: (u32, u32),
}

/// Decode a base64 PNG/JPEG, and re-encode it smaller when it is over the caps. `None` when it already fits or
/// cannot be decoded (left as it is; other formats are not touched).
pub fn fit_base64(data: &str, mime: &str) -> Option<Resized> {
    let bytes = base64_decode(data)?;
    let format = match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        _ => image::guess_format(&bytes).ok()?,
    };
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return None;
    }
    let img = image::load_from_memory_with_format(&bytes, format).ok()?;
    let from = (img.width(), img.height());
    if scale_for(from.0, from.1) >= 1.0 {
        return None;
    }
    let small = fit_image(img);
    let to = (small.width(), small.height());
    let mut out = std::io::Cursor::new(Vec::new());
    let mime = if format == ImageFormat::Png {
        small.write_to(&mut out, ImageFormat::Png).ok()?;
        "image/png"
    } else {
        small.to_rgb8().write_to(&mut out, ImageFormat::Jpeg).ok()?;
        "image/jpeg"
    };
    Some(Resized {
        data: base64_encode(out.get_ref()),
        mime,
        from,
        to,
    })
}

/// Shrink an Anthropic-style `{"type":"image","source":{"type":"base64",...}}` block in place. Returns the
/// sizes when it changed.
pub fn fit_block(block: &mut Value) -> Option<((u32, u32), (u32, u32))> {
    if block.get("type").and_then(Value::as_str) != Some("image") {
        return None;
    }
    let source = block.get_mut("source")?.as_object_mut()?;
    if source.get("type").and_then(Value::as_str) != Some("base64") {
        return None;
    }
    let mime = source
        .get("media_type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let r = fit_base64(source.get("data")?.as_str()?, &mime)?;
    source.insert("data".into(), Value::String(r.data));
    source.insert("media_type".into(), Value::String(r.mime.into()));
    Some((r.from, r.to))
}

/// Shrink every image block anywhere inside `value` (tool results, nested MCP content). Returns how many changed.
pub fn fit_all(value: &mut Value) -> usize {
    if fit_block(value).is_some() {
        return 1;
    }
    match value {
        Value::Array(items) => items.iter_mut().map(fit_all).sum(),
        Value::Object(map) => map.values_mut().map(fit_all).sum(),
        _ => 0,
    }
}

/// Replace every image block inside `value` with a short note. Returns how many were dropped.
pub fn drop_all(value: &mut Value, note: &str) -> usize {
    if value.get("type").and_then(Value::as_str) == Some("image") {
        *value = serde_json::json!({"type":"text","text":note});
        return 1;
    }
    match value {
        Value::Array(items) => items.iter_mut().map(|v| drop_all(v, note)).sum(),
        Value::Object(map) => map.values_mut().map(|v| drop_all(v, note)).sum(),
        _ => 0,
    }
}

/// The engine refused a picture for want of memory (Basalt: "no device memory for the image encoder").
pub fn is_encoder_oom(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    t.contains("image encoder") && (t.contains("no device memory") || t.contains("out of memory"))
        || t.contains("image could not be read")
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn base64_decode(value: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(value.len() / 4 * 3);
    let (mut buffer, mut bits) = (0u32, 0u8);
    for byte in value.bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | digit as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_b64(w: u32, h: u32) -> String {
        let img = DynamicImage::new_rgb8(w, h);
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        base64_encode(out.get_ref())
    }

    #[test]
    fn nested_results_and_drop() {
        let mut v = serde_json::json!([{"type":"tool_result","content":[{"type":"text","text":"x"},
            {"type":"image","source":{"type":"base64","media_type":"image/png","data":png_b64(3000, 2000)}}]}]);
        assert_eq!(fit_all(&mut v), 1);
        assert_eq!(drop_all(&mut v, "gone"), 1);
        assert_eq!(v[0]["content"][1]["text"], "gone");
        assert!(is_encoder_oom(
            "upstream 400: the image could not be read: qwen35: no device memory for the image encoder (1642 MiB)"
        ));
        assert!(!is_encoder_oom("prompt is too long"));
    }

    #[test]
    fn retina_viewport_fits() {
        // 1440x900 CSS at DPR 2.
        let s = scale_for(2880, 1800);
        assert!((2880.0 * s) <= MAX_SIDE as f64);
        assert!(2880.0 * s * 1800.0 * s <= MAX_PIXELS as f64);
    }

    #[test]
    fn full_page_fits_by_area() {
        let s = scale_for(1280, 12_000);
        assert!(1280.0 * s * 12_000.0 * s <= MAX_PIXELS as f64 + 1.0);
    }

    #[test]
    fn small_images_untouched() {
        assert_eq!(scale_for(1280, 800), 1.0);
        assert!(fit_base64(&png_b64(800, 600), "image/png").is_none());
    }

    #[test]
    fn block_is_shrunk_in_place() {
        let mut block = serde_json::json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":png_b64(2880, 1800)}});
        let (from, to) = fit_block(&mut block).expect("resized");
        assert_eq!(from, (2880, 1800));
        assert!(to.0 <= MAX_SIDE && (to.0 as u64 * to.1 as u64) <= MAX_PIXELS);
        let r = fit_base64(block["source"]["data"].as_str().unwrap(), "image/png");
        assert!(r.is_none(), "already within the caps");
    }
}
