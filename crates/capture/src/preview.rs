use anyhow::{Context, Result};
use base64::Engine as _;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};

fn fit_within(src_w: u32, src_h: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let src_w = src_w.max(1);
    let src_h = src_h.max(1);
    let max_w = max_width.max(1);
    let max_h = max_height.max(1);

    if src_w <= max_w && src_h <= max_h {
        (src_w, src_h)
    } else {
        let by_w_h = ((src_h as u64 * max_w as u64) / src_w as u64).max(1) as u32;
        if by_w_h <= max_h {
            (max_w, by_w_h)
        } else {
            let by_h_w = ((src_w as u64 * max_h as u64) / src_h as u64).max(1) as u32;
            (by_h_w, max_h)
        }
    }
}

/// Single-pass 8.8 fixed-point bilinear downscale (preserving aspect ratio, no upscaling)
/// with simultaneous RGBA->BGRA swizzle for 60 FPS GPUI `RenderImage` previews.
pub fn downscale_rgba_to_bgra(img: &RgbaImage, max_width: u32, max_height: u32) -> RgbaImage {
    let src_w = img.width().max(1);
    let src_h = img.height().max(1);
    let (dst_w, dst_h) = fit_within(src_w, src_h, max_width, max_height);
    let src = img.as_raw();
    let total_dst = (dst_w as usize) * (dst_h as usize) * 4;
    let mut dst = vec![0u8; total_dst];

    if dst_w == src_w && dst_h == src_h {
        for (s, d) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0.iter_mut())
        {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = 255;
        }
        return RgbaImage::from_raw(dst_w, dst_h, dst).expect("valid bgra buffer");
    }

    let src_w_us = src_w as usize;
    let src_h_us = src_h as usize;
    let dst_w_us = dst_w as usize;
    let dst_h_us = dst_h as usize;
    let row_stride = src_w_us * 4;
    let max_x = src_w_us - 1;
    let max_y = src_h_us - 1;

    let x_lut: Vec<(usize, usize, u32)> = (0..dst_w_us)
        .map(|dx| {
            let sx = if dst_w_us > 1 {
                ((dx as u64) * (max_x as u64) * 256) / ((dst_w_us - 1) as u64)
            } else {
                0
            };
            let x0 = (sx >> 8) as usize;
            let x1 = (x0 + 1).min(max_x);
            let wx = (sx & 255) as u32;
            (x0 * 4, x1 * 4, wx)
        })
        .collect();

    for dy in 0..dst_h_us {
        let sy = if dst_h_us > 1 {
            ((dy as u64) * (max_y as u64) * 256) / ((dst_h_us - 1) as u64)
        } else {
            0
        };
        let y0 = (sy >> 8) as usize;
        let y1 = (y0 + 1).min(max_y);
        let wy = (sy & 255) as u32;
        let iwy = 256 - wy;

        let row0 = &src[y0 * row_stride..(y0 + 1) * row_stride];
        let row1 = &src[y1 * row_stride..(y1 + 1) * row_stride];
        let dst_row = &mut dst[dy * dst_w_us * 4..(dy + 1) * dst_w_us * 4];

        for (dx, &(ox0, ox1, wx)) in x_lut.iter().enumerate() {
            let iwx = 256 - wx;
            let w00 = iwx * iwy;
            let w10 = wx * iwy;
            let w01 = iwx * wy;
            let w11 = wx * wy;

            let r = (row0[ox0] as u32 * w00
                + row0[ox1] as u32 * w10
                + row1[ox0] as u32 * w01
                + row1[ox1] as u32 * w11
                + 32_768)
                >> 16;
            let g = (row0[ox0 + 1] as u32 * w00
                + row0[ox1 + 1] as u32 * w10
                + row1[ox0 + 1] as u32 * w01
                + row1[ox1 + 1] as u32 * w11
                + 32_768)
                >> 16;
            let b = (row0[ox0 + 2] as u32 * w00
                + row0[ox1 + 2] as u32 * w10
                + row1[ox0 + 2] as u32 * w01
                + row1[ox1 + 2] as u32 * w11
                + 32_768)
                >> 16;

            let out = &mut dst_row[dx * 4..dx * 4 + 4];
            out[0] = b as u8;
            out[1] = g as u8;
            out[2] = r as u8;
            out[3] = 255;
        }
    }

    RgbaImage::from_raw(dst_w, dst_h, dst).expect("valid bgra buffer")
}

/// Downscales an RGBA frame to fit within `max_dim × max_dim` (no upscaling),
/// encodes it as RGB JPEG, and returns standard base64 text.
pub fn encode_rgba_to_jpeg_base64(img: &RgbaImage, max_dim: u32, quality: u8) -> Result<String> {
    let src_w = img.width().max(1);
    let src_h = img.height().max(1);
    let (dst_w, dst_h) = fit_within(src_w, src_h, max_dim, max_dim);

    let resized = if dst_w == src_w && dst_h == src_h {
        img.clone()
    } else {
        image::imageops::resize(img, dst_w, dst_h, FilterType::Triangle)
    };

    let rgb = DynamicImage::ImageRgba8(resized).to_rgb8();
    let mut buf = Vec::new();
    JpegEncoder::new_with_quality(&mut buf, quality.clamp(1, 100))
        .encode_image(&rgb)
        .context("failed to encode JPEG frame")?;

    Ok(base64::engine::general_purpose::STANDARD.encode(&buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn encodes_rgba_frame_to_scaled_jpeg_base64() {
        let frame = RgbaImage::from_pixel(1280, 720, Rgba([20, 120, 220, 255]));
        let b64 = encode_rgba_to_jpeg_base64(&frame, 1024, 80).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&b64)
            .unwrap();

        assert!(bytes.len() >= 2);
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);

        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
            .unwrap()
            .to_rgb8();
        assert_eq!(decoded.width(), 1024);
        assert_eq!(decoded.height(), 576);
    }

    #[test]
    fn bilinear_downscale_bgra_is_exact_and_fast() {
        let frame = RgbaImage::from_pixel(1920, 1080, Rgba([20, 120, 220, 255]));
        let started = std::time::Instant::now();
        let bgra = downscale_rgba_to_bgra(&frame, 880, 400);
        let elapsed_ms = started.elapsed().as_millis();

        assert_eq!(bgra.width(), 711);
        assert_eq!(bgra.height(), 400);
        assert_eq!(bgra.get_pixel(0, 0).0, [220, 120, 20, 255]);
        assert_eq!(bgra.get_pixel(355, 200).0, [220, 120, 20, 255]);
        assert_eq!(bgra.get_pixel(710, 399).0, [220, 120, 20, 255]);
        assert!(elapsed_ms < 20, "bilinear downscale too slow: {elapsed_ms}ms");
    }
}
