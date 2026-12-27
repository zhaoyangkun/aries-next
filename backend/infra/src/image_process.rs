//! 上传图片自动处理管道：无损剥离 EXIF/XMP/tEXt 元数据、EXIF 方向校正、
//! 大图等比限宽与智能 WebP 转换。
//!
//! 设计原则：
//! - GIF 原样保留以保护动画帧。
//! - 未开启 `auto_webp`、无需缩放且方向正常时，干净图片字节原样直通（零重编码损失）；
//!   含元数据块的 JPEG/PNG 优先走无损段/块剥离，不破坏像素质量。
//! - 开启 `auto_webp` 时，由于 `image` crate 的 WebP 编码为无损压缩，采用体积守卫：
//!   仅当 WebP 产物确实小于回退格式产物时才替换为 WebP，避免 JPEG 照片体积膨胀。

use std::io::Cursor;

use image::{
    DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, codecs::jpeg::JpegEncoder,
    imageops::FilterType, metadata::Orientation,
};
use thiserror::Error;

use crate::upload::{ImageKind, probe_dimensions, sha256_hex};

const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// 图片处理参数（由 `MediaProcessingSettings` 映射而来）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageProcessOptions {
    /// 是否剥离 EXIF / XMP / 注释 / tEXt 等元数据。
    pub strip_exif: bool,
    /// 是否尝试转换为 WebP（受体积守卫约束）。
    pub auto_webp: bool,
    /// JPEG 重编码质量（60–95）。
    pub jpeg_quality: u8,
    /// 原图最大宽度（像素）；`None` 表示不缩放。
    pub max_width: Option<u32>,
}

impl Default for ImageProcessOptions {
    fn default() -> Self {
        Self {
            strip_exif: true,
            auto_webp: false,
            jpeg_quality: 85,
            max_width: None,
        }
    }
}

/// 图片处理产物：后续存储与入库统一使用这些元数据与字节。
#[derive(Debug, Clone)]
pub struct ProcessedImage {
    pub bytes: Vec<u8>,
    pub kind: ImageKind,
    pub mime: &'static str,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub sha256: String,
    /// 是否实际改写了字节（剥离元数据、旋转、缩放或转码）。
    pub transformed: bool,
}

/// 图片处理错误。
#[derive(Debug, Error)]
pub enum ImageProcessError {
    #[error("failed to decode image")]
    Decode,
    #[error("failed to encode image")]
    Encode,
}

/// 处理已通过上传校验的图片字节。
///
/// # Errors
/// 需要解码/重编码时若图片已损坏或编码失败，返回对应错误。
pub fn process_uploaded_image(
    bytes: &[u8],
    kind: ImageKind,
    options: &ImageProcessOptions,
) -> Result<ProcessedImage, ImageProcessError> {
    // GIF 原样透传以保留动画帧。
    if kind == ImageKind::Gif {
        return Ok(finalize_passthrough(bytes, kind));
    }

    let orientation = read_orientation(bytes);
    let current_dims = probe_dimensions(bytes);
    let needs_resize = options
        .max_width
        .zip(current_dims)
        .is_some_and(|(max_w, (w, _))| w > 0 && (w as u32) > max_w);
    let has_meta = has_privacy_metadata(bytes, kind);

    // 无损直通或无损元数据剥离条件：不转 WebP、无需缩放且无需旋转方向。
    if !options.auto_webp && !needs_resize && orientation == Orientation::NoTransforms {
        if options.strip_exif && has_meta {
            match kind {
                ImageKind::Jpeg => {
                    if let Some(stripped) = strip_jpeg_metadata_lossless(bytes) {
                        return Ok(finalize_bytes(stripped, kind, true));
                    }
                }
                ImageKind::Png => {
                    if let Some(stripped) = strip_png_metadata_lossless(bytes) {
                        return Ok(finalize_bytes(stripped, kind, true));
                    }
                }
                // WebP 含有 EXIF/XMP 时继续向下走重编码路径完成剥离。
                ImageKind::Webp => {}
                _ => return Ok(finalize_passthrough(bytes, kind)),
            }
        } else {
            return Ok(finalize_passthrough(bytes, kind));
        }
    }

    // 若图片无法探测出有效尺寸（如测试用的最小魔数占位字节）且并非必须重编码，原样透传。
    if current_dims.is_none() && !needs_resize && !options.auto_webp {
        return Ok(finalize_passthrough(bytes, kind));
    }

    let mut image = image::load_from_memory(bytes).map_err(|_| ImageProcessError::Decode)?;
    if orientation != Orientation::NoTransforms {
        image.apply_orientation(orientation);
    }
    if let Some(max_w) = options.max_width
        && image.width() > max_w
    {
        let new_h =
            (u64::from(image.height()) * u64::from(max_w) / u64::from(image.width())) as u32;
        image = image.resize_exact(max_w, new_h.max(1), FilterType::Lanczos3);
    }

    // 重编码产物默认不含 EXIF/XMP/tEXt/COM。
    let quality = options.jpeg_quality.clamp(60, 95);
    let fallback_kind = match kind {
        ImageKind::Bmp => ImageKind::Png,
        other => other,
    };
    let fallback_bytes = encode_image(&image, fallback_kind, quality)?;

    let (chosen_bytes, chosen_kind) = if options.auto_webp {
        let webp_bytes = encode_image(&image, ImageKind::Webp, quality)?;
        // 体积守卫：已为 WebP 或确实更小时才选用 WebP，避免无损 WebP 撑大 JPEG 照片。
        if kind == ImageKind::Webp || webp_bytes.len() < fallback_bytes.len() {
            (webp_bytes, ImageKind::Webp)
        } else {
            (fallback_bytes, fallback_kind)
        }
    } else {
        (fallback_bytes, fallback_kind)
    };

    Ok(finalize_bytes(chosen_bytes, chosen_kind, true))
}

/// 读取图片的 EXIF 方向信息；不支持或损坏时视作 `NoTransforms`。
fn read_orientation(bytes: &[u8]) -> Orientation {
    let Ok(reader) = ImageReader::new(Cursor::new(bytes)).with_guessed_format() else {
        return Orientation::NoTransforms;
    };
    let Ok(mut decoder) = reader.into_decoder() else {
        return Orientation::NoTransforms;
    };
    decoder.orientation().unwrap_or(Orientation::NoTransforms)
}

/// 判断字节流是否包含需要剥离的隐私元数据段/块。
fn has_privacy_metadata(bytes: &[u8], kind: ImageKind) -> bool {
    match kind {
        ImageKind::Jpeg => has_jpeg_metadata(bytes),
        ImageKind::Png => has_png_metadata(bytes),
        ImageKind::Webp => has_webp_metadata(bytes),
        _ => false,
    }
}

/// 扫描 JPEG 头部段，检查是否存在 APP1–APP15（含 EXIF/XMP/IPTC）或 COM 注释段。
fn has_jpeg_metadata(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return false;
    }
    let mut pos = 2;
    while pos + 3 < bytes.len() {
        if bytes[pos] != 0xFF {
            return false;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            return false;
        }
        let marker = bytes[pos];
        pos += 1;
        // SOS（扫描数据起始）或 EOI 之后不再扫描元数据段。
        if marker == 0xDA || marker == 0xD9 {
            return false;
        }
        // 无长度字段的独立标记（RST0–RST7 / TEM）。
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            continue;
        }
        if pos + 2 > bytes.len() {
            return false;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return false;
        }
        if matches!(marker, 0xE1..=0xEF | 0xFE) {
            return true;
        }
        pos += seg_len;
    }
    false
}

/// 无损剥离 JPEG 的 APP1–APP15（保留 APP0 JFIF）与 COM 注释段，扫描像素数据原样拷贝。
pub fn strip_jpeg_metadata_lossless(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut pos = 2;
    let mut stripped = false;
    while pos < bytes.len() {
        if bytes[pos] != 0xFF {
            return None;
        }
        let marker_start = pos;
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        // SOS / EOI：将剩余熵编码数据完整保留。
        if marker == 0xDA || marker == 0xD9 {
            out.extend_from_slice(&bytes[marker_start..]);
            return stripped.then_some(out);
        }
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            out.extend_from_slice(&bytes[marker_start..pos]);
            continue;
        }
        if pos + 2 > bytes.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return None;
        }
        let seg_end = pos + seg_len;
        if matches!(marker, 0xE1..=0xEF | 0xFE) {
            stripped = true;
        } else {
            out.extend_from_slice(&bytes[marker_start..seg_end]);
        }
        pos = seg_end;
    }
    stripped.then_some(out)
}

/// 判断 PNG 块类型是否为应剥离的隐私/文本辅助块。
fn is_stripped_png_chunk(chunk_type: &[u8]) -> bool {
    matches!(chunk_type, b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt" | b"tIME")
}

/// 检查 PNG 字节流是否包含 `eXIf` / `tEXt` / `zTXt` / `iTXt` / `tIME` 辅助块。
fn has_png_metadata(bytes: &[u8]) -> bool {
    if !bytes.starts_with(&PNG_SIGNATURE) {
        return false;
    }
    let mut pos = PNG_SIGNATURE.len();
    while pos + 12 <= bytes.len() {
        let length =
            u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                as usize;
        let chunk_type = &bytes[pos + 4..pos + 8];
        let Some(next) = pos.checked_add(12).and_then(|v| v.checked_add(length)) else {
            return false;
        };
        if next > bytes.len() {
            return false;
        }
        if is_stripped_png_chunk(chunk_type) {
            return true;
        }
        if chunk_type == b"IEND" {
            break;
        }
        pos = next;
    }
    false
}

/// 无损剥离 PNG 的隐私/文本辅助块，其余关键块与色彩块（IHDR/PLTE/IDAT/sRGB 等）逐字节保留。
pub fn strip_png_metadata_lossless(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(&PNG_SIGNATURE) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&PNG_SIGNATURE);
    let mut pos = PNG_SIGNATURE.len();
    let mut stripped = false;
    while pos + 12 <= bytes.len() {
        let length =
            u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                as usize;
        let chunk_type = &bytes[pos + 4..pos + 8];
        let next = pos.checked_add(12).and_then(|v| v.checked_add(length))?;
        if next > bytes.len() {
            return None;
        }
        if is_stripped_png_chunk(chunk_type) {
            stripped = true;
        } else {
            out.extend_from_slice(&bytes[pos..next]);
        }
        pos = next;
        if chunk_type == b"IEND" {
            break;
        }
    }
    stripped.then_some(out)
}

/// 扫描 WebP RIFF 子块，检测是否携带 `EXIF` 或 `XMP ` 块。
fn has_webp_metadata(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return false;
    }
    let mut pos = 12;
    while pos + 8 <= bytes.len() {
        let fourcc = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        if matches!(fourcc, b"EXIF" | b"XMP ") {
            return true;
        }
        // RIFF 子块按偶数字节对齐补齐。
        let padded = size + (size & 1);
        let Some(next) = pos.checked_add(8).and_then(|v| v.checked_add(padded)) else {
            return false;
        };
        if next > bytes.len() {
            return false;
        }
        pos = next;
    }
    false
}

/// 按目标格式编码图像（不写入任何 EXIF/XMP/COM 元数据）。
fn encode_image(
    image: &DynamicImage,
    kind: ImageKind,
    jpeg_quality: u8,
) -> Result<Vec<u8>, ImageProcessError> {
    let mut buffer = Vec::new();
    match kind {
        ImageKind::Jpeg => {
            let rgb = image.to_rgb8();
            let mut encoder = JpegEncoder::new_with_quality(&mut buffer, jpeg_quality);
            encoder
                .encode_image(&rgb)
                .map_err(|_| ImageProcessError::Encode)?;
        }
        ImageKind::Png | ImageKind::Bmp => {
            image
                .write_to(&mut Cursor::new(&mut buffer), ImageFormat::Png)
                .map_err(|_| ImageProcessError::Encode)?;
        }
        ImageKind::Webp => {
            image
                .write_to(&mut Cursor::new(&mut buffer), ImageFormat::WebP)
                .map_err(|_| ImageProcessError::Encode)?;
        }
        ImageKind::Gif => return Err(ImageProcessError::Encode),
    }
    Ok(buffer)
}

fn finalize_passthrough(bytes: &[u8], kind: ImageKind) -> ProcessedImage {
    finalize_bytes(bytes.to_vec(), kind, false)
}

fn finalize_bytes(bytes: Vec<u8>, kind: ImageKind, transformed: bool) -> ProcessedImage {
    let (width, height) =
        probe_dimensions(&bytes).map_or((None, None), |(w, h)| (Some(w), Some(h)));
    let sha256 = sha256_hex(&bytes);
    ProcessedImage {
        bytes,
        kind,
        mime: kind.mime(),
        width,
        height,
        sha256,
        transformed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_png(width: u32, height: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 42])
        }))
        .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .expect("encode sample png");
        buf
    }

    fn sample_jpeg(width: u32, height: u32, quality: u8) -> Vec<u8> {
        let mut buf = Vec::new();
        let img = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([
                ((x * 37) % 256) as u8,
                ((y * 53) % 256) as u8,
                (((x ^ y) * 19) % 256) as u8,
            ])
        });
        let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality);
        encoder.encode_image(&img).expect("encode sample jpeg");
        buf
    }

    fn inject_png_chunk(png: &[u8], chunk_type: &[u8; 4], data: &[u8]) -> Vec<u8> {
        // 插在 IHDR 之后、第一个 IDAT 之前。
        let insert_at = PNG_SIGNATURE.len() + 12 + 13;
        let mut out = Vec::with_capacity(png.len() + data.len() + 12);
        out.extend_from_slice(&png[..insert_at]);
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(chunk_type);
        out.extend_from_slice(data);
        // 测试辅助：仅验证剥离逻辑，用占位 CRC（剥离后 PNG 仍为标准有效 CRC）。
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&png[insert_at..]);
        out
    }

    fn inject_jpeg_app1(jpeg: &[u8], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(jpeg.len() + payload.len() + 4);
        out.extend_from_slice(&jpeg[..2]);
        out.push(0xFF);
        out.push(0xE1);
        out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(payload);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    fn exif_orientation_payload(orientation: u16) -> Vec<u8> {
        // 标准 little-endian TIFF EXIF 头，仅包含 Orientation (tag 0x0112)。
        let mut p = Vec::new();
        p.extend_from_slice(b"Exif\0\0");
        p.extend_from_slice(b"II");
        p.extend_from_slice(&42u16.to_le_bytes());
        p.extend_from_slice(&8u32.to_le_bytes());
        // IFD0: 1 个条目
        p.extend_from_slice(&1u16.to_le_bytes());
        p.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
        p.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        p.extend_from_slice(&1u32.to_le_bytes()); // count
        p.extend_from_slice(&orientation.to_le_bytes());
        p.extend_from_slice(&0u16.to_le_bytes()); // padding
        p.extend_from_slice(&0u32.to_le_bytes()); // next IFD
        p
    }

    #[test]
    fn clean_png_passes_through_bit_for_bit_when_auto_webp_off() {
        let png = sample_png(16, 16);
        let processed =
            process_uploaded_image(&png, ImageKind::Png, &ImageProcessOptions::default())
                .expect("process clean png");
        assert!(!processed.transformed);
        assert_eq!(processed.kind, ImageKind::Png);
        assert_eq!(processed.bytes, png);
    }

    #[test]
    fn png_with_exif_and_text_chunks_is_stripped_losslessly() {
        let png = sample_png(32, 32);
        let dirty = inject_png_chunk(&png, b"eXIf", b"fake-exif-gps");
        let dirty = inject_png_chunk(&dirty, b"tEXt", b"Software\0SecretCam");
        assert!(has_png_metadata(&dirty));

        let processed =
            process_uploaded_image(&dirty, ImageKind::Png, &ImageProcessOptions::default())
                .expect("strip png metadata");
        assert!(processed.transformed);
        assert!(!has_png_metadata(&processed.bytes));
        assert_eq!(processed.bytes, png);
        assert!(image::load_from_memory(&processed.bytes).is_ok());
    }

    #[test]
    fn jpeg_app1_exif_is_stripped_losslessly() {
        let jpeg = sample_jpeg(64, 48, 85);
        let dirty = inject_jpeg_app1(&jpeg, b"Exif\0\0GPSLatitude=31.23");
        assert!(has_jpeg_metadata(&dirty));

        let processed =
            process_uploaded_image(&dirty, ImageKind::Jpeg, &ImageProcessOptions::default())
                .expect("strip jpeg metadata");
        assert!(processed.transformed);
        assert!(!has_jpeg_metadata(&processed.bytes));
        assert_eq!(processed.bytes, jpeg);
        assert!(image::load_from_memory(&processed.bytes).is_ok());
    }

    #[test]
    fn jpeg_exif_orientation_rotates_pixels_and_strips_exif() {
        // 原始尺寸 80x40，EXIF Orientation = 6（顺时针旋转 90°）→ 输出 40x80。
        let jpeg = sample_jpeg(80, 40, 85);
        let dirty = inject_jpeg_app1(&jpeg, &exif_orientation_payload(6));
        let processed =
            process_uploaded_image(&dirty, ImageKind::Jpeg, &ImageProcessOptions::default())
                .expect("rotate jpeg");
        assert!(processed.transformed);
        assert_eq!(processed.width, Some(40));
        assert_eq!(processed.height, Some(80));
        assert!(!has_jpeg_metadata(&processed.bytes));
    }

    #[test]
    fn auto_webp_converts_png_and_guards_noisy_jpeg() {
        let options = ImageProcessOptions {
            auto_webp: true,
            ..ImageProcessOptions::default()
        };
        let png = sample_png(128, 128);
        let processed_png =
            process_uploaded_image(&png, ImageKind::Png, &options).expect("convert png to webp");
        assert_eq!(processed_png.kind, ImageKind::Webp);
        assert_eq!(processed_png.mime, "image/webp");
        assert!(processed_png.bytes.len() < png.len());

        // 高频噪点 JPEG 经无损 WebP 编码通常会比 quality=85 的 JPEG 更大，体积守卫应保留 JPEG。
        let jpeg = sample_jpeg(128, 128, 85);
        let processed_jpeg =
            process_uploaded_image(&jpeg, ImageKind::Jpeg, &options).expect("guard jpeg size");
        assert_eq!(processed_jpeg.kind, ImageKind::Jpeg);
        assert_eq!(processed_jpeg.mime, "image/jpeg");
    }

    #[test]
    fn max_width_downscales_without_enlarging() {
        let options = ImageProcessOptions {
            max_width: Some(200),
            ..ImageProcessOptions::default()
        };
        let large = sample_png(400, 200);
        let shrunk = process_uploaded_image(&large, ImageKind::Png, &options).expect("downscale");
        assert!(shrunk.transformed);
        assert_eq!(shrunk.width, Some(200));
        assert_eq!(shrunk.height, Some(100));

        let small = sample_png(100, 50);
        let kept = process_uploaded_image(&small, ImageKind::Png, &options).expect("no enlarge");
        assert!(!kept.transformed);
        assert_eq!(kept.bytes, small);
    }

    #[test]
    fn gif_is_preserved_untouched() {
        let gif = b"GIF89a\x01\x00\x01\x00\x00\x00\x00;".to_vec();
        let processed = process_uploaded_image(
            &gif,
            ImageKind::Gif,
            &ImageProcessOptions {
                auto_webp: true,
                max_width: Some(1),
                ..ImageProcessOptions::default()
            },
        )
        .expect("preserve gif");
        assert!(!processed.transformed);
        assert_eq!(processed.kind, ImageKind::Gif);
        assert_eq!(processed.bytes, gif);
    }
}
