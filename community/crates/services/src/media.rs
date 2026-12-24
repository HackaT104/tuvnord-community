//! Kiểm và làm sạch tệp tải lên. Loại tệp chỉ xác định bằng nội dung; ảnh luôn được giải mã rồi mã hóa lại nên EXIF/GPS,
//! dữ liệu nối đuôi và mã lạ trong siêu dữ liệu đều mất. PDF giữ nguyên byte (không làm sạch được) nên phải chờ quét virus.
use std::{io::Cursor, num::NonZeroU64};

use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};

use crate::qa::ServiceError;

pub const MAX_UPLOAD: usize = 5 * 1024 * 1024;
/// Ảnh lớn hơn mức này bị từ chối trước khi giải mã.
const MAX_SIDE: u32 = 12_000;
const MAX_PIXELS: u64 = 40_000_000;
/// Bộ nhớ tối đa cho ảnh đã giải mã.
const MAX_DECODED: u64 = 128 * 1024 * 1024;
/// Ảnh tĩnh lớn hơn được thu nhỏ về mức này (tính theo diện tích để ảnh chụp màn hình dài vẫn đọc được chữ).
const KEEP_PIXELS: u64 = 6_000_000;
/// Tổng điểm ảnh của mọi khung GIF động.
const MAX_GIF_PIXELS: u64 = 100_000_000;
const MAX_GIF_SIDE: u16 = 4_096;
const MAX_GIF_FRAMES: u32 = 1_000;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
/// PNG không trong suốt mà vẫn nặng hơn mức này thì chuyển sang JPEG.
const PNG_TO_JPEG: usize = 3 * 1024 * 1024;

#[derive(Debug)]
pub struct Media {
    pub kind: &'static str,
    pub mime: &'static str,
    pub name: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq)]
enum Sniffed {
    Png,
    Jpeg,
    Webp,
    Gif,
    Pdf,
}

const BAD_TYPE: ServiceError =
    ServiceError::Invalid("Chỉ nhận ảnh PNG, JPEG, WebP, GIF hoặc tệp PDF");
const BAD_NAME: ServiceError = ServiceError::Invalid("Đuôi tệp không khớp với nội dung tệp");
const BROKEN: ServiceError = ServiceError::Invalid("Tệp bị hỏng hoặc không đọc được");
const TOO_LARGE: ServiceError =
    ServiceError::Invalid("Ảnh có kích thước quá lớn, hãy thu nhỏ rồi thử lại");

fn sniff(b: &[u8]) -> Option<Sniffed> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Sniffed::Png)
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Sniffed::Jpeg)
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some(Sniffed::Gif)
    } else if b.len() > 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        Some(Sniffed::Webp)
    } else if b.starts_with(b"%PDF-") {
        Some(Sniffed::Pdf)
    } else {
        None
    }
}

/// Ký tự ẩn và ký tự đảo chiều chữ (U+202E) có thể làm đuôi tệp trông như loại khác.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// (phần tên, phần đuôi viết thường). Tên chỉ để hiển thị, không bao giờ thành đường dẫn.
fn split_name(raw: &str) -> (String, String) {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = base
        .chars()
        .filter(|c| !c.is_control() && !is_invisible(*c))
        .collect();
    let (stem, ext) = clean.rsplit_once('.').unwrap_or((clean.as_str(), ""));
    let stem: String = stem.trim_matches(['.', ' ']).chars().take(120).collect();
    (
        if stem.is_empty() { "tep".into() } else { stem },
        ext.trim().to_lowercase(),
    )
}

/// Việc nặng CPU/RAM: gọi trong `spawn_blocking`, từng tệp một.
pub fn process(bytes: Vec<u8>, raw_name: &str) -> Result<Media, ServiceError> {
    let kind = sniff(&bytes).ok_or(BAD_TYPE)?;
    let (stem, ext) = split_name(raw_name);
    let ok: &[&str] = match kind {
        Sniffed::Png => &["png"],
        Sniffed::Jpeg => &["jpg", "jpeg", "jfif"],
        Sniffed::Webp => &["webp"],
        Sniffed::Gif => &["gif"],
        Sniffed::Pdf => &["pdf"],
    };
    if !ok.contains(&ext.as_str()) {
        return Err(BAD_NAME);
    }
    let done = |mime, ext: &str, w: u32, h: u32, data: Vec<u8>| {
        if data.len() > MAX_OUTPUT {
            return Err(TOO_LARGE);
        }
        Ok(Media {
            kind: "image",
            mime,
            name: format!("{stem}.{ext}"),
            width: i32::try_from(w).ok(),
            height: i32::try_from(h).ok(),
            data,
        })
    };
    match kind {
        Sniffed::Pdf => {
            let tail = &bytes[bytes.len().saturating_sub(1024)..];
            if !tail.windows(5).any(|w| w == b"%%EOF") {
                return Err(BROKEN);
            }
            Ok(Media {
                kind: "pdf",
                mime: "application/pdf",
                name: format!("{stem}.pdf"),
                width: None,
                height: None,
                data: bytes,
            })
        }
        Sniffed::Gif => {
            let (w, h, data) = regif(&bytes)?;
            done("image/gif", "gif", w.into(), h.into(), data)
        }
        Sniffed::Png | Sniffed::Jpeg | Sniffed::Webp => {
            let img = decode(&bytes, kind)?;
            drop(bytes);
            let (w, h) = (img.width(), img.height());
            if kind != Sniffed::Jpeg {
                let alpha = img.color().has_alpha();
                if kind == Sniffed::Png || alpha {
                    let data = png(&img)?;
                    if alpha || data.len() <= PNG_TO_JPEG {
                        return done("image/png", "png", w, h, data);
                    }
                }
            }
            done("image/jpeg", "jpg", w, h, jpeg(&img)?)
        }
    }
}

/// Loại tệp thật của ảnh bìa khóa học. Giải mã thử để ảnh hỏng không thành ô trống; nội dung giữ nguyên như ở LMS.
pub fn cover_mime(bytes: &[u8]) -> Result<&'static str, ServiceError> {
    let kind = sniff(bytes).ok_or(BAD_TYPE)?;
    let mime = match kind {
        Sniffed::Webp => "image/webp",
        Sniffed::Jpeg => "image/jpeg",
        Sniffed::Png => "image/png",
        Sniffed::Gif | Sniffed::Pdf => return Err(BAD_TYPE),
    };
    decode(bytes, kind)?;
    Ok(mime)
}

fn decode(bytes: &[u8], kind: Sniffed) -> Result<DynamicImage, ServiceError> {
    let format = match kind {
        Sniffed::Png => ImageFormat::Png,
        Sniffed::Webp => ImageFormat::WebP,
        _ => ImageFormat::Jpeg,
    };
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED);
    let mut r = ImageReader::with_format(Cursor::new(bytes), format);
    r.limits(limits);
    let fail = |e: image::ImageError| match e {
        image::ImageError::Limits(_) => TOO_LARGE,
        _ => BROKEN,
    };
    let mut d = r.into_decoder().map_err(fail)?;
    // Kích thước đọc từ phần đầu tệp, trước khi cấp phát bộ nhớ cho điểm ảnh.
    let (w, h) = d.dimensions();
    let area = u64::from(w) * u64::from(h);
    if area == 0 {
        return Err(BROKEN);
    }
    if w > MAX_SIDE || h > MAX_SIDE || area > MAX_PIXELS || d.total_bytes() > MAX_DECODED {
        return Err(TOO_LARGE);
    }
    // Chiều chụp nằm trong EXIF: áp vào điểm ảnh trước khi EXIF bị bỏ.
    let turn = d
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(d).map_err(fail)?;
    if area > KEEP_PIXELS {
        let k = (KEEP_PIXELS as f64 / area as f64).sqrt();
        let side = |v: u32| ((f64::from(v) * k) as u32).max(1);
        img = img.thumbnail_exact(side(w), side(h));
    }
    img.apply_orientation(turn);
    // 8 bit mỗi kênh; giữ kênh trong suốt nếu có.
    Ok(if img.color().has_alpha() {
        DynamicImage::ImageRgba8(img.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(img.into_rgb8())
    })
}

fn png(img: &DynamicImage) -> Result<Vec<u8>, ServiceError> {
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(
            img.as_bytes(),
            img.width(),
            img.height(),
            img.color().into(),
        )
        .map_err(|_| BROKEN)?;
    Ok(out)
}

fn jpeg(img: &DynamicImage) -> Result<Vec<u8>, ServiceError> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 85)
        .encode_image(img)
        .map_err(|_| BROKEN)?;
    Ok(out)
}

/// Ghi lại GIF từng khung với bảng màu gốc: giữ chuyển động, bỏ chú thích, XMP và mọi khối mở rộng khác.
fn regif(bytes: &[u8]) -> Result<(u16, u16, Vec<u8>), ServiceError> {
    let mut o = gif::DecodeOptions::new();
    o.set_color_output(gif::ColorOutput::Indexed);
    o.check_frame_consistency(true);
    if let Some(n) = NonZeroU64::new(64 * 1024 * 1024) {
        o.set_memory_limit(gif::MemoryLimit::Bytes(n));
    }
    let mut d = o.read_info(bytes).map_err(|_| BROKEN)?;
    let (w, h) = (d.width(), d.height());
    if w == 0 || h == 0 {
        return Err(BROKEN);
    }
    if w > MAX_GIF_SIDE || h > MAX_GIF_SIDE {
        return Err(TOO_LARGE);
    }
    let palette = d.global_palette().unwrap_or_default().to_vec();
    let mut out = Vec::new();
    let mut e = gif::Encoder::new(&mut out, w, h, &palette).map_err(|_| BROKEN)?;
    let (mut frames, mut pixels) = (0u32, 0u64);
    // Đọc phần đầu của khung trước, kiểm trần rồi mới giải nén.
    while let Some(info) = d.next_frame_info().map_err(|_| BROKEN)? {
        let mut f = info.clone();
        frames += 1;
        pixels += u64::from(f.width) * u64::from(f.height);
        if frames > MAX_GIF_FRAMES || pixels > MAX_GIF_PIXELS {
            return Err(TOO_LARGE);
        }
        if frames == 1 {
            // Khối lặp (NETSCAPE) đứng trước khung đầu tiên.
            e.set_repeat(d.repeat()).map_err(|_| BROKEN)?;
        }
        let mut buf = vec![0; d.buffer_size()];
        d.read_into_buffer(&mut buf).map_err(|_| BROKEN)?;
        f.buffer = buf.into();
        f.interlaced = false;
        e.write_frame(&f).map_err(|_| BROKEN)?;
    }
    drop(e);
    if frames == 0 {
        return Err(BROKEN);
    }
    Ok((w, h, out))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn encoded(f: ImageFormat, w: u32, h: u32) -> Vec<u8> {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| {
            // Nửa trái đỏ, nửa phải xanh: đủ để kiểm chiều xoay.
            image::Rgb(if x < w / 2 {
                [220, (y % 7) as u8, 0]
            } else {
                [0, 0, 220]
            })
        }));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, f).unwrap();
        out.into_inner()
    }
    /// Chèn khối APP1/EXIF có Orientation và một chuỗi giả làm tọa độ GPS.
    fn with_exif(jpeg: &[u8], orientation: u8) -> Vec<u8> {
        let mut tiff = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        tiff.extend([orientation, 0, 0, 0, 0, 0, 0, 0]);
        tiff.extend(b"GPS 10.7769,106.7009");
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
        out.extend(((tiff.len() + 8) as u16).to_be_bytes());
        out.extend(b"Exif\0\0");
        out.extend(tiff);
        out.extend(&jpeg[2..]);
        out
    }
    fn has(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }
    fn msg(r: Result<Media, ServiceError>) -> &'static str {
        match r {
            Err(ServiceError::Invalid(m)) => m,
            other => panic!("phải bị từ chối: {other:?}"),
        }
    }

    #[test]
    fn exif_and_gps_are_dropped_after_applying_orientation() {
        let src = with_exif(&encoded(ImageFormat::Jpeg, 80, 40), 6);
        assert!(has(&src, b"GPS 10.7769"));
        let m = process(src, "IMG_1.JPG").unwrap();
        assert_eq!((m.width, m.height), (Some(40), Some(80)), "đã xoay 90°");
        assert!(!has(&m.data, b"GPS") && !has(&m.data, b"Exif"));
        // Xoay phải: nửa trái (đỏ) lên trên.
        let img = image::load_from_memory(&m.data).unwrap().into_rgb8();
        assert!(img.get_pixel(20, 5)[0] > 150 && img.get_pixel(20, 75)[2] > 150);
        assert_eq!((m.mime, m.name.as_str()), ("image/jpeg", "IMG_1.jpg"));
    }

    #[test]
    fn trailing_payload_and_metadata_do_not_survive() {
        for (f, name) in [
            (ImageFormat::Png, "a.png"),
            (ImageFormat::Jpeg, "a.jpg"),
            (ImageFormat::WebP, "a.webp"),
        ] {
            let mut b = encoded(f, 30, 20);
            b.extend(b"<script>alert(1)</script>PK\x03\x04");
            let m = process(b, name).unwrap();
            assert!(
                !has(&m.data, b"<script>") && !has(&m.data, b"PK\x03\x04"),
                "{name}"
            );
            assert_eq!((m.width, m.height), (Some(30), Some(20)));
            assert!(m.mime == "image/png" || m.mime == "image/jpeg");
        }
    }

    #[test]
    fn type_comes_from_content_and_must_match_the_extension() {
        for (b, name) in [
            (
                b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>".to_vec(),
                "a.svg",
            ),
            (
                b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
                "a.png",
            ),
            (b"<html><script>1</script>".to_vec(), "a.jpg"),
            (b"MZ\x90\0".to_vec(), "a.pdf"),
            (vec![], "a.png"),
        ] {
            assert!(msg(process(b, name)).starts_with("Chỉ nhận"), "{name}");
        }
        for name in [
            "a.jpg",
            "a.png.exe",
            "a.html",
            "a",
            "a.pdf",
            "a\u{202e}gnp.exe",
        ] {
            assert!(
                msg(process(encoded(ImageFormat::Png, 4, 4), name)).starts_with("Đuôi"),
                "{name}"
            );
        }
        assert!(msg(process(b"\x89PNG\r\n\x1a\n rac".to_vec(), "a.png")).contains("hỏng"));
        let cut = encoded(ImageFormat::Png, 60, 60);
        assert!(msg(process(cut[..cut.len() / 2].to_vec(), "a.png")).contains("hỏng"));
    }

    #[test]
    fn decompression_bomb_is_rejected_from_the_header() {
        // PNG hợp lệ 4×4 bị sửa kích thước khai báo thành 30000×30000 (kèm CRC đúng).
        let mut b = encoded(ImageFormat::Png, 4, 4);
        b[16..20].copy_from_slice(&30_000u32.to_be_bytes());
        b[20..24].copy_from_slice(&30_000u32.to_be_bytes());
        let mut crc = 0xFFFF_FFFFu32;
        for x in &b[12..29] {
            crc ^= u32::from(*x);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        b[29..33].copy_from_slice(&(!crc).to_be_bytes());
        assert!(msg(process(b, "a.png")).contains("quá lớn"));
        // Nén rất nhỏ nhưng diện tích vượt trần.
        let mut big = Cursor::new(Vec::new());
        DynamicImage::new_luma8(11_000, 4_000)
            .write_to(&mut big, ImageFormat::Png)
            .unwrap();
        assert!(msg(process(big.into_inner(), "a.png")).contains("quá lớn"));
    }

    #[test]
    fn large_photo_is_scaled_down_and_keeps_its_ratio() {
        let m = process(encoded(ImageFormat::Jpeg, 4000, 3000), "a.jpeg").unwrap();
        let (w, h) = (m.width.unwrap(), m.height.unwrap());
        assert!(i64::from(w) * i64::from(h) <= KEEP_PIXELS as i64);
        assert!(
            (f64::from(w) / f64::from(h) - 4.0 / 3.0).abs() < 0.01,
            "{w}×{h}"
        );
    }

    fn animated(frames: usize, w: u16, h: u16) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = gif::Encoder::new(&mut out, w, h, &[255, 0, 0, 0, 0, 255]).unwrap();
        e.set_repeat(gif::Repeat::Infinite).unwrap();
        e.write_raw_extension(gif::AnyExtension(0xFE), &[b"<script>bi mat</script>"])
            .unwrap();
        for i in 0..frames {
            e.write_frame(&gif::Frame {
                width: w,
                height: h,
                delay: 7,
                buffer: vec![(i % 2) as u8; usize::from(w) * usize::from(h)].into(),
                ..Default::default()
            })
            .unwrap();
        }
        drop(e);
        out
    }

    #[test]
    fn gif_keeps_animation_but_not_comments() {
        let src = animated(5, 20, 10);
        assert!(has(&src, b"<script>"));
        let m = process(src, "a.gif").unwrap();
        assert!(!has(&m.data, b"<script>"));
        let mut d = gif::DecodeOptions::new()
            .read_info(m.data.as_slice())
            .unwrap();
        let mut seen = vec![];
        while let Some(f) = d.read_next_frame().unwrap() {
            assert_eq!((f.delay, f.width, f.height), (7, 20, 10));
            seen.push(f.buffer[0]);
        }
        assert_eq!(seen, [0, 1, 0, 1, 0]);
        assert_eq!(d.repeat(), gif::Repeat::Infinite);
        assert!(msg(process(animated(1001, 2, 2), "a.gif")).contains("quá lớn"));
        assert!(msg(process(animated(12, 3000, 3000), "a.gif")).contains("quá lớn"));
    }

    #[test]
    fn pdf_needs_header_and_trailer() {
        let ok = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec();
        let m = process(ok.clone(), "../../etc/T\u{e0}i li\u{1ec7}u.PDF").unwrap();
        assert_eq!(
            (m.kind, m.name.as_str(), &m.data),
            ("pdf", "Tài liệu.pdf", &ok)
        );
        assert!(msg(process(b"%PDF-1.7 rac".to_vec(), "a.pdf")).contains("hỏng"));
        // PDF giấu sau dữ liệu khác không được coi là PDF.
        assert!(msg(process([b"GIF".to_vec(), ok].concat(), "a.pdf")).starts_with("Chỉ nhận"));
    }

    #[test]
    fn names_never_carry_paths_or_control_characters() {
        assert_eq!(
            split_name("C:\\a\\b\\anh.PNG"),
            ("anh".into(), "png".into())
        );
        assert_eq!(
            split_name("../../x\r\nSet-Cookie: a.png").0,
            "xSet-Cookie: a"
        );
        assert_eq!(split_name(".png").0, "tep");
        assert_eq!(
            split_name(&format!("{}.png", "ă".repeat(500)))
                .0
                .chars()
                .count(),
            120
        );
    }
}
