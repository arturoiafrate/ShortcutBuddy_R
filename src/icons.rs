use std::io::Cursor;

use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage, imageops::FilterType};

pub(crate) const MAX_ICON_FILE_BYTES: usize = 1024 * 1024;
const MAX_INPUT_DIMENSION: u32 = 1024;
const MAX_OUTPUT_DIMENSION: u32 = 128;
const MAX_DECODE_ALLOC: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum IconError {
    TooLarge,
    Unsupported,
    Invalid,
    TooManyPixels,
}

impl IconError {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::TooLarge => "L'icona supera il limite di 1 MiB.",
            Self::Unsupported => crate::lang::t("Scegli un file PNG o ICO."),
            Self::Invalid => crate::lang::t("Impossibile leggere l'icona selezionata."),
            Self::TooManyPixels => crate::lang::t("Icona troppo grande: massimo 1024×1024."),
        }
    }
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_INPUT_DIMENSION);
    limits.max_image_height = Some(MAX_INPUT_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    limits
}

pub(crate) fn normalize_icon_file(bytes: &[u8]) -> Result<Vec<u8>, IconError> {
    if bytes.len() > MAX_ICON_FILE_BYTES {
        return Err(IconError::TooLarge);
    }
    let format = image::guess_format(bytes).map_err(|_| IconError::Unsupported)?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Ico) {
        return Err(IconError::Unsupported);
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    let image = reader.decode().map_err(|error| {
        if matches!(error, image::ImageError::Limits(_)) {
            IconError::TooManyPixels
        } else {
            IconError::Invalid
        }
    })?;
    normalize_image(image)
}

pub(crate) fn normalize_rgba(rgba: Vec<u8>, width: u32, height: u32) -> Result<Vec<u8>, IconError> {
    if width == 0 || height == 0 {
        return Err(IconError::Invalid);
    }
    if width > MAX_INPUT_DIMENSION || height > MAX_INPUT_DIMENSION {
        return Err(IconError::TooManyPixels);
    }
    let image = RgbaImage::from_raw(width, height, rgba).ok_or(IconError::Invalid)?;
    normalize_image(DynamicImage::ImageRgba8(image))
}

fn normalize_image(image: DynamicImage) -> Result<Vec<u8>, IconError> {
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return Err(IconError::Invalid);
    }
    if width > MAX_INPUT_DIMENSION || height > MAX_INPUT_DIMENSION {
        return Err(IconError::TooManyPixels);
    }
    let normalized = if width > MAX_OUTPUT_DIMENSION || height > MAX_OUTPUT_DIMENSION {
        image.resize(
            MAX_OUTPUT_DIMENSION,
            MAX_OUTPUT_DIMENSION,
            FilterType::Lanczos3,
        )
    } else {
        image
    };
    let mut png = Vec::new();
    normalized
        .to_rgba8()
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|_| IconError::Invalid)?;
    Ok(png)
}

pub(crate) fn decode_icon_png(png: &[u8]) -> Result<(Vec<u8>, u32, u32), IconError> {
    let format = image::guess_format(png).map_err(|_| IconError::Invalid)?;
    if format != ImageFormat::Png {
        return Err(IconError::Invalid);
    }
    let mut reader = ImageReader::with_format(Cursor::new(png), format);
    reader.limits(limits());
    let image = reader.decode().map_err(|_| IconError::Invalid)?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok((rgba.into_raw(), width, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{
        ExtendedColorType,
        codecs::ico::{IcoEncoder, IcoFrame},
    };

    fn render_png(width: u32, height: u32, alpha: u8) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            rgba.extend_from_slice(&[10, 120, 240, alpha]);
        }
        normalize_rgba(rgba, width, height).unwrap()
    }

    #[test]
    fn normalizes_png_and_preserves_alpha() {
        let png = render_png(64, 64, 180);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let (rgba, width, height) = decode_icon_png(&png).unwrap();
        assert_eq!((width, height), (64, 64));
        assert_eq!(&rgba[..4], &[10, 120, 240, 180]);
    }

    #[test]
    fn downsizes_large_icons_while_keeping_aspect_ratio() {
        let png = render_png(512, 256, 255);
        let (_, width, height) = decode_icon_png(&png).unwrap();
        assert_eq!(max_dimension(width, height), 128);
        assert_eq!((width, height), (128, 64));
    }

    #[test]
    fn accepts_ico_files_and_rejects_other_formats() {
        let rgba = RgbaImage::from_pixel(32, 32, image::Rgba([5, 6, 7, 255]));
        let mut ico = Vec::new();
        let frame = IcoFrame::as_png(rgba.as_raw(), 32, 32, ExtendedColorType::Rgba8).unwrap();
        IcoEncoder::new(&mut ico).encode_images(&[frame]).unwrap();
        let normalized = normalize_icon_file(&ico).unwrap();
        assert_eq!(decode_icon_png(&normalized).unwrap().1, 32);

        const BMP: &[u8] = b"BMnot-an-icon";
        assert_eq!(normalize_icon_file(BMP), Err(IconError::Unsupported));
        assert_eq!(normalize_icon_file(&[0u8; 8]), Err(IconError::Unsupported));
    }

    #[test]
    fn rejects_oversized_or_truncated_inputs() {
        let oversized = vec![0u8; MAX_ICON_FILE_BYTES + 1];
        assert_eq!(normalize_icon_file(&oversized), Err(IconError::TooLarge));
        let png = render_png(64, 64, 255);
        assert_eq!(
            normalize_icon_file(&png[..png.len() / 2]),
            Err(IconError::Invalid)
        );
        assert_eq!(normalize_rgba(vec![0; 16], 3, 3), Err(IconError::Invalid));
    }

    fn max_dimension(width: u32, height: u32) -> u32 {
        width.max(height)
    }
}
