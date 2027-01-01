use std::{
    fs::OpenOptions,
    io::{Cursor, Read},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
const MAX_DIMENSION: u32 = 16_384;
const MAX_PIXELS: u64 = 24 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

pub type Wallpaper = image::RgbaImage;

pub fn load(path: &Path, dim_percent: i64) -> Result<Wallpaper> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .with_context(|| format!("open wallpaper {}", path.display()))?;
    let metadata = file.metadata()?;
    ensure!(metadata.is_file(), "wallpaper must be a regular file");
    ensure!(metadata.len() <= MAX_FILE_BYTES, "wallpaper exceeds 64 MiB");
    let mut encoded = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut encoded)?;
    ensure!(
        encoded.len() as u64 <= MAX_FILE_BYTES,
        "wallpaper exceeds 64 MiB"
    );

    let mut reader = ImageReader::new(Cursor::new(encoded)).with_guessed_format()?;
    ensure!(
        matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)),
        "wallpaper must be PNG or JPEG"
    );
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_PIXELS * 8);
    reader.limits(limits);
    let decoder = reader.into_decoder().context("read wallpaper header")?;
    let (width, height) = decoder.dimensions();
    check_size(width, height)?;
    let mut wallpaper = DynamicImage::from_decoder(decoder)
        .context("decode wallpaper")?
        .into_rgba8();
    let brightness = (100 - dim_percent.clamp(0, 100)) as u16;
    if brightness < 100 {
        for pixel in wallpaper.pixels_mut() {
            for channel in &mut pixel.0[..3] {
                *channel = ((u16::from(*channel) * brightness + 50) / 100) as u8;
            }
        }
    }
    Ok(wallpaper)
}

fn check_size(width: u32, height: u32) -> Result<()> {
    ensure!(
        width > 0
            && height > 0
            && width <= MAX_DIMENSION
            && height <= MAX_DIMENSION
            && u64::from(width) * u64::from(height) <= MAX_PIXELS,
        "unsupported wallpaper dimensions {width} × {height}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn bounded_decode_preserves_rgba() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("wallpaper.png");
        RgbaImage::from_fn(4, 2, |x, _| {
            Rgba(match x {
                1 => [180, 60, 30, 255],
                2 => [200, 100, 0, 0],
                _ => [0, 0, 0, 255],
            })
        })
        .save(&path)?;

        let wallpaper = load(&path, 0)?;
        assert_eq!(wallpaper.dimensions(), (4, 2));
        assert_eq!(wallpaper.get_pixel(1, 0).0, [180, 60, 30, 255]);
        assert_eq!(wallpaper.get_pixel(2, 0).0, [200, 100, 0, 0]);
        let dimmed = load(&path, 20)?;
        assert_eq!(dimmed.get_pixel(1, 0).0, [144, 48, 24, 255]);
        assert_eq!(dimmed.get_pixel(2, 0).0, [160, 80, 0, 0]);
        assert!(check_size(16_384, 16_384).is_err());
        Ok(())
    }
}
