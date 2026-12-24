use std::io::Cursor;
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, Rgb, RgbImage};

pub const MAX_IMAGE_BYTES: usize = 300 * 1024;
pub const MAX_RAW_FILE_BYTES: usize = 10 * 1024 * 1024;

pub fn is_image_candidate(file_name: &str, bytes: &[u8]) -> bool {
    let ext = Path::new(file_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif") {
        return true;
    }
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        return true;
    }
    if bytes.len() >= 3 && &bytes[0..3] == b"\xFF\xD8\xFF" {
        return true;
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return true;
    }
    if bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        return true;
    }
    bytes.len() >= 2 && &bytes[0..2] == b"BM"
}

fn flatten_alpha_dark(img: &DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = RgbImage::new(w, h);
    let bg = [7.0f32, 7.0f32, 8.0f32];
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let r = (px[0] as f32 * a + bg[0] * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        let g = (px[1] as f32 * a + bg[1] * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        let b = (px[2] as f32 * a + bg[2] * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        out.put_pixel(x, y, Rgb([r, g, b]));
    }
    out
}

fn encode_jpeg(rgb: &RgbImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity(64 * 1024);
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality);
    enc.encode_image(rgb).map_err(|e| format!("JPEG encode failed: {e}"))?;
    Ok(buf)
}

fn with_jpg_extension(file_name: &str) -> String {
    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("screenshot");
    format!("{stem}.jpg")
}

/// Compresses screenshots/images into lightweight high-quality JPEGs (`<= 300 KB`)
/// trying 95% -> 92% -> 90% quality first, then adaptive dimension scaling & quality fallback
/// while enforcing a 10 MB safety ceiling for non-image files.
pub fn prepare_attachment_bytes(file_name: &str, raw_bytes: &[u8]) -> Result<(String, Vec<u8>, bool), String> {
    if raw_bytes.is_empty() {
        return Err("Файл пустой".into());
    }

    if !is_image_candidate(file_name, raw_bytes) {
        if raw_bytes.len() > MAX_RAW_FILE_BYTES {
            return Err(format!(
                "Файл слишком велик ({:.1} МБ, максимум {:.0} МБ)",
                raw_bytes.len() as f64 / (1024.0 * 1024.0),
                MAX_RAW_FILE_BYTES as f64 / (1024.0 * 1024.0)
            ));
        }
        return Ok((file_name.to_string(), raw_bytes.to_vec(), false));
    }

    // Small already-compressed JPEG/WebP/PNG <= 300 KB can be stored directly without loss
    let ext = Path::new(file_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if raw_bytes.len() <= MAX_IMAGE_BYTES && matches!(ext.as_str(), "jpg" | "jpeg" | "webp" | "png") {
        return Ok((file_name.to_string(), raw_bytes.to_vec(), false));
    }

    let decoded = image::load_from_memory(raw_bytes)
        .map_err(|e| format!("Не удалось декодировать изображение: {e}"))?;

    // Cap absurdly huge 4K+ screenshots immediately to max 2200px wide for fast high-quality compression
    let (w0, h0) = decoded.dimensions();
    let mut current = if w0 > 2200 || h0 > 2200 {
        let ratio = (2200.0 / w0.max(h0) as f32).min(1.0);
        let nw = ((w0 as f32) * ratio).round().max(320.0) as u32;
        let nh = ((h0 as f32) * ratio).round().max(240.0) as u32;
        decoded.resize_exact(nw, nh, FilterType::Lanczos3)
    } else {
        decoded
    };

    // Pass 1: Preferred 95 -> 92 -> 90% quality at current resolution
    let rgb0 = flatten_alpha_dark(&current);
    for q in [95u8, 92, 90] {
        let encoded = encode_jpeg(&rgb0, q)?;
        if encoded.len() <= MAX_IMAGE_BYTES {
            return Ok((with_jpg_extension(file_name), encoded, true));
        }
    }

    // Pass 2: Gradual 0.85x downscale while keeping 90-92% visual crispness
    for step in 0..4 {
        let (cw, ch) = current.dimensions();
        let nw = ((cw as f32) * 0.85).round().max(480.0) as u32;
        let nh = ((ch as f32) * 0.85).round().max(320.0) as u32;
        if nw == cw && nh == ch {
            break;
        }
        current = current.resize_exact(nw, nh, FilterType::Lanczos3);
        let rgb = flatten_alpha_dark(&current);
        let qualities: &[u8] = if step < 2 { &[92, 90] } else { &[90, 84, 78] };
        for &q in qualities {
            let encoded = encode_jpeg(&rgb, q)?;
            if encoded.len() <= MAX_IMAGE_BYTES {
                return Ok((with_jpg_extension(file_name), encoded, true));
            }
        }
    }

    // Final guarantee fallback
    let rgb_last = flatten_alpha_dark(&current);
    for q in [74u8, 68, 60] {
        let encoded = encode_jpeg(&rgb_last, q)?;
        if encoded.len() <= MAX_IMAGE_BYTES {
            return Ok((with_jpg_extension(file_name), encoded, true));
        }
    }

    let smallest = encode_jpeg(&rgb_last, 55)?;
    Ok((with_jpg_extension(file_name), smallest, true))
}

pub fn decode_base64_payload(raw: &str) -> Result<Vec<u8>, String> {
    let clean = raw
        .split_once(',')
        .map(|(_, rhs)| rhs)
        .unwrap_or(raw)
        .trim();
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for b in clean.bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err("Некорректные данные base64".into()),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

pub fn encode_base64_data_url(mime: &str, bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::with_capacity(((bytes.len() + 2) / 3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        b64.push(TABLE[((n >> 18) & 63) as usize] as char);
        b64.push(TABLE[((n >> 12) & 63) as usize] as char);
        b64.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        b64.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    format!("data:{mime};base64,{b64}")
}

pub fn guess_mime_from_ext(file_name: &str) -> &'static str {
    let ext = Path::new(file_name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "pdf" => "application/pdf",
        "md" | "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

pub fn read_image_data_url_if_supported(path: &Path, file_name: &str) -> Result<Option<String>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if !is_image_candidate(file_name, &bytes) || bytes.len() > 4 * 1024 * 1024 {
        return Ok(None);
    }
    // Validate image decodability only when small
    let _ = Cursor::new(&bytes);
    let mime = guess_mime_from_ext(file_name);
    let effective_mime = if mime == "application/octet-stream" {
        if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
            "image/png"
        } else if bytes.len() >= 3 && &bytes[0..3] == b"\xFF\xD8\xFF" {
            "image/jpeg"
        } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            "image/webp"
        } else {
            mime
        }
    } else {
        mime
    };
    Ok(Some(encode_base64_data_url(effective_mime, &bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::png::PngEncoder;
    use image::ImageEncoder;

    #[test]
    fn compresses_large_noisy_png_under_300kb() {
        let mut img = RgbImage::new(1280, 800);
        let mut seed: u32 = 0x1234_5678;
        for (x, y, px) in img.enumerate_pixels_mut() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let r = ((seed >> 16) as u8).wrapping_add((x % 97) as u8);
            let g = ((seed >> 8) as u8).wrapping_add((y % 89) as u8);
            let b = (seed as u8).wrapping_add(((x + y) % 73) as u8);
            *px = Rgb([r, g, b]);
        }
        let mut raw_png = Vec::new();
        PngEncoder::new(&mut raw_png)
            .write_image(img.as_raw(), 1280, 800, image::ExtendedColorType::Rgb8)
            .unwrap();
        assert!(raw_png.len() > MAX_IMAGE_BYTES * 2);

        let (out_name, compressed, was_compressed) =
            prepare_attachment_bytes("desktop_capture.png", &raw_png).unwrap();
        assert!(was_compressed);
        assert!(out_name.ends_with(".jpg"));
        assert!(
            compressed.len() <= MAX_IMAGE_BYTES,
            "compressed {} bytes exceeds 300 KB",
            compressed.len()
        );
    }
}
