use std::{borrow::Cow, io::Cursor};

use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
    RgbaImage,
    codecs::{bmp::BmpDecoder, png::PngEncoder},
};

use crate::clipboard::{self, MAX_IMAGE_BYTES, MAX_IMAGE_DIMENSION, MAX_IMAGE_PIXELS};

fn png_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_IMAGE_PIXELS * 4 + 1024 * 1024);
    limits
}

fn dimensions_allowed(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_IMAGE_DIMENSION
        && height <= MAX_IMAGE_DIMENSION
        && u64::from(width) * u64::from(height) <= MAX_IMAGE_PIXELS
}

pub(crate) fn decode_png_rgba(png: &[u8]) -> Option<RgbaImage> {
    let mut reader = ImageReader::with_format(Cursor::new(png), ImageFormat::Png);
    reader.limits(png_limits());
    let image = reader.decode().ok()?;
    if !dimensions_allowed(image.width(), image.height()) {
        return None;
    }
    Some(image.to_rgba8())
}

pub(crate) fn encode_png(rgba: &RgbaImage) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            ExtendedColorType::Rgba8,
        )
        .ok()?;
    if png.len() > MAX_IMAGE_BYTES {
        return None;
    }
    Some(png)
}

pub(crate) fn validate_png(png: &[u8]) -> bool {
    clipboard::image_info(png).is_some() && decode_png_rgba(png).is_some()
}

/// The decoder mishandles V4/V5 bitfield offsets; rewrite those headers to V3 with the masks kept inline.
fn prepare_dib(dib: &[u8]) -> Option<Cow<'_, [u8]>> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?) as usize;
    if header_size < 12 || header_size > dib.len() {
        return None;
    }
    let compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    if header_size >= 108 && matches!(compression, 3 | 6) {
        let mut converted = Vec::with_capacity(56 + dib.len() - header_size);
        converted.extend_from_slice(&dib[..40]);
        converted[0..4].copy_from_slice(&56u32.to_le_bytes());
        converted[16..20].copy_from_slice(&3u32.to_le_bytes());
        converted.extend_from_slice(&dib[40..56]);
        converted.extend_from_slice(&dib[header_size..]);
        return Some(Cow::Owned(converted));
    }
    Some(Cow::Borrowed(dib))
}

pub(crate) fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    let prepared = prepare_dib(dib)?;
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(prepared.as_ref())).ok()?;
    let (width, height) = decoder.dimensions();
    if !dimensions_allowed(width, height) {
        return None;
    }
    let image = DynamicImage::from_decoder(decoder).ok()?;
    let png = encode_png(&image.to_rgba8())?;
    clipboard::image_info(&png)?;
    Some(png)
}

pub(crate) fn png_to_dib(png: &[u8]) -> Option<Vec<u8>> {
    let rgba = decode_png_rgba(png)?;
    let (width, height) = rgba.dimensions();
    let row_bytes = (width as usize).checked_mul(3)?.checked_add(3)? & !3;
    let pixel_bytes = row_bytes.checked_mul(height as usize)?;
    if pixel_bytes > u32::MAX as usize {
        return None;
    }
    let mut dib = Vec::with_capacity(40 + pixel_bytes);
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(width as i32).to_le_bytes());
    dib.extend_from_slice(&(height as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&24u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    let raw = rgba.as_raw();
    let stride = width as usize * 4;
    let padding = row_bytes - width as usize * 3;
    for y in (0..height as usize).rev() {
        let row = &raw[y * stride..(y + 1) * stride];
        for pixel in row.as_chunks::<4>().0 {
            dib.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
        dib.resize(dib.len() + padding, 0);
    }
    Some(dib)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn sample_image(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            Rgba([
                (x * 37 % 256) as u8,
                (y * 53 % 256) as u8,
                ((x + y) * 17 % 256) as u8,
                if x == 0 && y == 0 { 128 } else { 255 },
            ])
        })
    }

    fn sample_png(width: u32, height: u32) -> Vec<u8> {
        encode_png(&sample_image(width, height)).unwrap()
    }

    fn dib_v4_or_v5(image: &RgbaImage, header_size: u32) -> Vec<u8> {
        let (width, height) = image.dimensions();
        let mut dib = Vec::new();
        dib.extend_from_slice(&header_size.to_le_bytes());
        dib.extend_from_slice(&(width as i32).to_le_bytes());
        dib.extend_from_slice(&(height as i32).to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        dib.extend_from_slice(&3u32.to_le_bytes());
        dib.extend_from_slice(&(width * height * 4).to_le_bytes());
        dib.extend_from_slice(&[0u8; 16]);
        dib.extend_from_slice(&0x00ff_0000u32.to_le_bytes());
        dib.extend_from_slice(&0x0000_ff00u32.to_le_bytes());
        dib.extend_from_slice(&0x0000_00ffu32.to_le_bytes());
        dib.extend_from_slice(&0xff00_0000u32.to_le_bytes());
        dib.extend_from_slice(&0x7352_4742u32.to_le_bytes());
        dib.resize(header_size as usize, 0);
        for y in (0..height).rev() {
            for x in 0..width {
                let p = image.get_pixel(x, y).0;
                dib.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
            }
        }
        dib
    }

    #[test]
    fn png_roundtrip_and_validation_enforce_limits() {
        let png = sample_png(7, 5);
        assert!(validate_png(&png));
        assert!(!validate_png(&png[..png.len() / 2]));
        assert!(!validate_png(b"not a png"));
        let decoded = decode_png_rgba(&png).unwrap();
        assert_eq!(decoded.dimensions(), (7, 5));
        assert_eq!(decoded, sample_image(7, 5));
    }

    #[test]
    fn png_to_dib_writes_24bit_info_header_and_roundtrips_colors() {
        let png = sample_png(5, 3);
        let dib = png_to_dib(&png).unwrap();
        assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(dib[4..8].try_into().unwrap()), 5);
        assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 3);
        assert_eq!(u16::from_le_bytes(dib[14..16].try_into().unwrap()), 24);
        assert_eq!(u32::from_le_bytes(dib[16..20].try_into().unwrap()), 0);
        assert_eq!(dib.len(), 40 + 16 * 3);

        let roundtrip = decode_png_rgba(&dib_to_png(&dib).unwrap()).unwrap();
        let original = decode_png_rgba(&png).unwrap();
        assert_eq!(roundtrip.dimensions(), (5, 3));
        for (expected, actual) in original.pixels().zip(roundtrip.pixels()) {
            assert_eq!(&expected.0[..3], &actual.0[..3]);
            assert_eq!(actual.0[3], 255);
        }
    }

    #[test]
    fn dib_to_png_accepts_v4_and_v5_bitfields_with_alpha() {
        let image = sample_image(4, 3);
        for header_size in [108u32, 124u32] {
            let dib = dib_v4_or_v5(&image, header_size);
            let png = dib_to_png(&dib).unwrap();
            let decoded = decode_png_rgba(&png).unwrap();
            assert_eq!(decoded, image, "header size {header_size}");
        }
    }

    #[test]
    fn dib_variants_reject_truncated_or_oversized_headers() {
        assert!(dib_to_png(&[]).is_none());
        assert!(dib_to_png(&[0u8; 12]).is_none());
        let mut dib = dib_v4_or_v5(&sample_image(2, 2), 108);
        dib[0..4].copy_from_slice(&8u32.to_le_bytes());
        assert!(dib_to_png(&dib).is_none());
        let mut oversized = dib_v4_or_v5(&sample_image(2, 2), 108);
        oversized[4..8].copy_from_slice((MAX_IMAGE_DIMENSION + 1).to_le_bytes().as_ref());
        assert!(dib_to_png(&oversized).is_none());
        let mut truncated = dib_v4_or_v5(&sample_image(4, 4), 108);
        truncated.truncate(80);
        assert!(dib_to_png(&truncated).is_none());
    }
}
