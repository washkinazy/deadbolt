use std::{
    fs::OpenOptions,
    io::{Cursor, Read},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use tiny_skia::{
    Color, FilterQuality, IntSize, Paint, Pattern, Pixmap, Rect, SpreadMode, Transform,
};

const MAX_DIMENSION: u32 = 16_384;
const MAX_PIXELS: u64 = 24 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

pub struct Wallpaper(Pixmap);

impl Wallpaper {
    pub fn load(path: &Path) -> Result<Self> {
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
        let size = IntSize::from_wh(width, height).context("invalid wallpaper dimensions")?;
        let mut data = DynamicImage::from_decoder(decoder)
            .context("decode wallpaper")?
            .into_rgba8()
            .into_raw();
        for [red, green, blue, alpha] in data.as_chunks_mut::<4>().0 {
            let alpha = u16::from(*alpha);
            for channel in [red, green, blue] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        Ok(Self(
            Pixmap::from_vec(data, size).context("prepare wallpaper")?,
        ))
    }

    pub fn render(&self, width: u32, height: u32, background: [u8; 4]) -> Result<Vec<u8>> {
        check_size(width, height)?;
        let mut output = Pixmap::new(width, height).context("allocate wallpaper buffer")?;
        let [red, green, blue, _] = background;
        output.fill(Color::from_rgba8(red, green, blue, 255));

        let (width, height) = (width as f32, height as f32);
        let (source_width, source_height) = (self.0.width() as f32, self.0.height() as f32);
        let scale = (width / source_width).max(height / source_height);
        let transform = Transform::from_row(
            scale,
            0.0,
            0.0,
            scale,
            (width - source_width * scale) / 2.0,
            (height - source_height * scale) / 2.0,
        );
        let bounds =
            Rect::from_xywh(0.0, 0.0, width, height).context("invalid wallpaper bounds")?;
        let paint = Paint {
            shader: Pattern::new(
                self.0.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Bilinear,
                1.0,
                transform,
            ),
            ..Paint::default()
        };
        output.fill_rect(bounds, &paint, Transform::identity(), None);

        let mut data = output.take();
        for pixel in data.as_chunks_mut::<4>().0 {
            *pixel = u32::from_be_bytes([0, pixel[0], pixel[1], pixel[2]]).to_ne_bytes();
        }
        Ok(data)
    }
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
    fn center_crops_and_composites_over_the_theme_background() -> Result<()> {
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

        let wallpaper = Wallpaper::load(&path)?;
        let pixels = wallpaper.render(2, 2, [46, 52, 64, 255])?;
        let foreground = 0x00b43c1e_u32.to_ne_bytes();
        let background = 0x002e3440_u32.to_ne_bytes();
        assert_eq!(
            pixels,
            [foreground, background, foreground, background].concat()
        );
        Ok(())
    }
}
