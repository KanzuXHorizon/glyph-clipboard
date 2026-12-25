/// Safe bounded decoder for Windows `CF_DIB` / `CF_DIBV5` uncompressed 24/32-bit bitmaps.
/// Zero external image crates; guards against oversized/malformed payloads.
pub const MAX_IMAGE_DIM: u32 = 8192;
pub const MAX_RGBA_BYTES: usize = 64 * 1024 * 1024; // 64 MiB

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn decode_dib_to_rgba(dib: &[u8]) -> Result<DecodedImage, &'static str> {
    if dib.len() < 40 {
        return Err("DIB header too short");
    }
    let header_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]) as usize;
    if header_size < 40 || header_size > dib.len() {
        return Err("invalid DIB header size");
    }
    let width_i = i32::from_le_bytes([dib[4], dib[5], dib[6], dib[7]]);
    let height_i = i32::from_le_bytes([dib[8], dib[9], dib[10], dib[11]]);
    let bit_count = u16::from_le_bytes([dib[14], dib[15]]);
    let compression = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);

    if width_i <= 0 || height_i == 0 {
        return Err("invalid DIB dimensions");
    }
    let width = width_i as u32;
    let top_down = height_i < 0;
    let height = height_i.unsigned_abs();
    if width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err("image dimensions exceed limit");
    }
    // BI_RGB = 0, BI_BITFIELDS = 3 (common for 32-bit CF_DIBV5).
    if compression != 0 && !(compression == 3 && bit_count == 32) {
        return Err("unsupported DIB compression");
    }
    if bit_count != 24 && bit_count != 32 {
        return Err("unsupported DIB bit depth");
    }

    let rgba_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or("image size overflow")?;
    if rgba_len > MAX_RGBA_BYTES {
        return Err("decoded image exceeds memory budget");
    }

    let bytes_per_pixel = (bit_count / 8) as usize;
    let raw_row = (width as usize).checked_mul(bytes_per_pixel).ok_or("row overflow")?;
    let stride = (raw_row + 3) & !3; // 4-byte aligned DIB rows
    let color_mask_bytes = if compression == 3 && header_size == 40 { 12 } else { 0 };
    let pixel_offset = header_size + color_mask_bytes;
    let needed = pixel_offset
        .checked_add(stride.checked_mul(height as usize).ok_or("data overflow")?)
        .ok_or("data overflow")?;
    if dib.len() < needed {
        return Err("truncated DIB pixel data");
    }

    let mut rgba = vec![0u8; rgba_len];
    for y in 0..height as usize {
        let src_y = if top_down { y } else { height as usize - 1 - y };
        let src_row = &dib[pixel_offset + src_y * stride..];
        let dst_row = &mut rgba[y * (width as usize) * 4..];
        for x in 0..width as usize {
            let si = x * bytes_per_pixel;
            let di = x * 4;
            dst_row[di] = src_row[si + 2];     // R
            dst_row[di + 1] = src_row[si + 1]; // G
            dst_row[di + 2] = src_row[si];     // B
            dst_row[di + 3] = if bytes_per_pixel == 4 {
                let a = src_row[si + 3];
                if a == 0 { 255 } else { a }
            } else {
                255
            };
        }
    }

    Ok(DecodedImage { width, height, rgba })
}

/// Downscales an RGBA image using nearest-neighbor into a bounded thumbnail (`max_edge`).
pub fn make_thumbnail(img: &DecodedImage, max_edge: u32) -> DecodedImage {
    if img.width <= max_edge && img.height <= max_edge {
        return img.clone();
    }
    let scale = (max_edge as f32) / (img.width.max(img.height) as f32);
    let tw = ((img.width as f32) * scale).round().max(1.0) as u32;
    let th = ((img.height as f32) * scale).round().max(1.0) as u32;
    let mut out = vec![0u8; (tw as usize) * (th as usize) * 4];
    for ty in 0..th as usize {
        let sy = ((ty as f32) / (th as f32) * (img.height as f32)) as usize;
        for tx in 0..tw as usize {
            let sx = ((tx as f32) / (tw as f32) * (img.width as f32)) as usize;
            let si = (sy * (img.width as usize) + sx) * 4;
            let di = (ty * (tw as usize) + tx) * 4;
            out[di..di + 4].copy_from_slice(&img.rgba[si..si + 4]);
        }
    }
    DecodedImage {
        width: tw,
        height: th,
        rgba: out,
    }
}

/// Applies anti-aliased alpha masking to the 4 corners of an RGBA image so `iced::widget::image`
/// under `tiny-skia` renders true rounded corners without overflowing container borders.
pub fn apply_rounded_corners(img: &mut DecodedImage, radius: f32) {
    let r = radius.max(0.0).min(img.width as f32 * 0.5).min(img.height as f32 * 0.5);
    if r <= 0.0 || img.width == 0 || img.height == 0 {
        return;
    }
    let w = img.width as usize;
    let h = img.height as usize;
    for y in 0..h {
        let fy = y as f32 + 0.5;
        let dy = if fy < r {
            r - fy
        } else if fy > h as f32 - r {
            fy - (h as f32 - r)
        } else {
            continue;
        };
        for x in 0..w {
            let fx = x as f32 + 0.5;
            let dx = if fx < r {
                r - fx
            } else if fx > w as f32 - r {
                fx - (w as f32 - r)
            } else {
                continue;
            };
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r - 0.5 {
                let coverage = (r + 0.5 - dist).clamp(0.0, 1.0);
                let idx = (y * w + x) * 4 + 3;
                img.rgba[idx] = ((img.rgba[idx] as f32) * coverage).round() as u8;
            }
        }
    }
}

/// Builds a bounded thumbnail with anti-aliased rounded corners.
pub fn make_rounded_thumbnail(img: &DecodedImage, max_edge: u32, radius: f32) -> DecodedImage {
    let mut thumb = make_thumbnail(img, max_edge);
    apply_rounded_corners(&mut thumb, radius);
    thumb
}

/// Encodes an RGBA image into a lossless 32-bit bottom-up Windows `CF_DIB` payload
/// (BITMAPINFOHEADER + BGRA pixels) suitable for `SetClipboardData(CF_DIB, ...)`.
pub fn encode_rgba_to_dib(img: &DecodedImage) -> Vec<u8> {
    let w = img.width as usize;
    let h = img.height as usize;
    let header_len = 40usize;
    let pixel_len = w * h * 4;
    let mut out = Vec::with_capacity(header_len + pixel_len);
    out.extend_from_slice(&(header_len as u32).to_le_bytes()); // biSize
    out.extend_from_slice(&(img.width as i32).to_le_bytes());  // biWidth
    out.extend_from_slice(&(img.height as i32).to_le_bytes()); // biHeight (bottom-up)
    out.extend_from_slice(&1u16.to_le_bytes());                // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes());               // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes());                // biCompression (BI_RGB)
    out.extend_from_slice(&(pixel_len as u32).to_le_bytes());  // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes());                // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes());                // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes());                // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes());                // biClrImportant

    out.resize(header_len + pixel_len, 0);
    for y in 0..h {
        let src_y = h - 1 - y;
        let src_row = &img.rgba[src_y * w * 4..(src_y + 1) * w * 4];
        let dst_row = &mut out[header_len + y * w * 4..header_len + (y + 1) * w * 4];
        for x in 0..w {
            let i = x * 4;
            dst_row[i] = src_row[i + 2];     // B
            dst_row[i + 1] = src_row[i + 1]; // G
            dst_row[i + 2] = src_row[i];     // R
            dst_row[i + 3] = src_row[i + 3]; // A
        }
    }
    out
}

/// Encodes an RGBA image into a standalone Windows `.bmp` file (14-byte file header + DIB).
pub fn encode_rgba_to_bmp(img: &DecodedImage) -> Vec<u8> {
    let dib = encode_rgba_to_dib(img);
    let total_size = 14 + dib.len();
    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(total_size as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(54u32).to_le_bytes()); // pixel offset = 14 + 40
    out.extend_from_slice(&dib);
    out
}
