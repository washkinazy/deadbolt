use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

const BACKGROUND: u32 = 0x00101a24;
const ACCENT: [u8; 4] = [100, 215, 194, 255];
const TEXT: [u8; 4] = [235, 242, 249, 255];
const SECONDARY: [u8; 4] = [173, 189, 207, 255];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Enter,
    Checking,
    Denied,
    TooLong,
}

pub struct Panel {
    fonts: FontSystem,
    glyphs: SwashCache,
}

impl Panel {
    pub fn new() -> Self {
        Self {
            fonts: FontSystem::new(),
            glyphs: SwashCache::new(),
        }
    }

    pub fn draw(
        &mut self,
        canvas: &mut [u8],
        size: (u32, u32),
        scale: u32,
        status: Status,
        count: usize,
        caps_lock: bool,
    ) {
        let (width, height) = size;
        let background = BACKGROUND.to_ne_bytes();
        canvas
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|pixel| *pixel = background);

        let card_width = width.saturating_sub(32 * scale).min(420 * scale);
        let card_height = height.saturating_sub(32 * scale).min(194 * scale);
        if card_width < 120 * scale || card_height < 150 * scale {
            return;
        }
        let Some(mut card) = Pixmap::new(card_width, card_height) else {
            return;
        };
        card.fill(tiny_skia::Color::from_rgba8(16, 26, 36, 255));
        let factor = scale as f32;
        let logical_width = (card_width / scale) as f32;
        let logical_height = (card_height / scale) as f32;
        let transform = Transform::from_scale(factor, factor);
        rounded(
            &mut card,
            [0.0, 0.0, logical_width, logical_height],
            20.0,
            [45, 64, 81, 255],
            transform,
        );
        rounded(
            &mut card,
            [1.0, 1.0, logical_width - 2.0, logical_height - 2.0],
            19.0,
            [27, 41, 56, 255],
            transform,
        );

        self.text(
            &mut card,
            "Session locked",
            [24.0, 20.0],
            24.0 * factor,
            factor,
            TEXT,
        );
        let footer = match status {
            Status::Enter if caps_lock => "Caps Lock is on",
            Status::Enter => "Press Enter to unlock",
            Status::Checking => "Checking password…",
            Status::Denied => "Could not unlock. Try again.",
            Status::TooLong => "Password too long. Press Escape to reset.",
        };
        rounded(
            &mut card,
            [24.0, 68.0, logical_width - 48.0, 44.0],
            8.0,
            [16, 26, 36, 255],
            transform,
        );
        let field = if count == 0 {
            "Password".into()
        } else {
            "•".repeat(count.min(19))
        };
        self.text(
            &mut card,
            &field,
            [38.0, 78.0],
            17.0 * factor,
            factor,
            if count == 0 { SECONDARY } else { ACCENT },
        );
        self.text(
            &mut card,
            footer,
            [24.0, 124.0],
            14.0 * factor,
            factor,
            SECONDARY,
        );

        let left = ((width - card_width) / 2) as usize;
        let top = ((height - card_height) / 2) as usize;
        let stride = width as usize * 4;
        for (index, line) in card
            .data()
            .chunks_exact(card_width as usize * 4)
            .enumerate()
        {
            let start = (top + index) * stride + left * 4;
            let target = &mut canvas[start..start + line.len()];
            for (dst, rgba) in target
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(line.as_chunks::<4>().0)
            {
                *dst = u32::from_be_bytes([0, rgba[0], rgba[1], rgba[2]]).to_ne_bytes();
            }
        }
    }

    fn text(
        &mut self,
        card: &mut Pixmap,
        text: &str,
        origin: [f32; 2],
        size: f32,
        scale: f32,
        color: [u8; 4],
    ) {
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.15));
        buffer.set_text(
            &mut self.fonts,
            text,
            &Attrs::new()
                .family(Family::SansSerif)
                .weight(Weight::SEMIBOLD),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        let width = card.width() as i32;
        let height = card.height() as i32;
        let origin_x = (origin[0] * scale) as i32;
        let origin_y = (origin[1] * scale) as i32;
        let data = card.data_mut();
        buffer.draw(
            &mut self.fonts,
            &mut self.glyphs,
            Color::rgba(color[0], color[1], color[2], color[3]),
            |x, y, _, _, ink| {
                let x = origin_x + x;
                let y = origin_y + y;
                if (0..width - (16.0 * scale) as i32).contains(&x) && (0..height).contains(&y) {
                    let start = ((y * width + x) * 4) as usize;
                    let alpha = u16::from(ink.a());
                    for (dst, src) in
                        data[start..start + 3]
                            .iter_mut()
                            .zip([ink.r(), ink.g(), ink.b()])
                    {
                        *dst = ((u16::from(src) * alpha + u16::from(*dst) * (255 - alpha)) / 255)
                            as u8;
                    }
                }
            },
        );
    }
}

fn rounded(canvas: &mut Pixmap, area: [f32; 4], radius: f32, color: [u8; 4], transform: Transform) {
    let [x, y, width, height] = area;
    let right = x + width;
    let bottom = y + height;
    let r = radius.min(width / 2.0).min(height / 2.0);
    let mut path = PathBuilder::new();
    path.move_to(x + r, y);
    path.line_to(right - r, y);
    path.quad_to(right, y, right, y + r);
    path.line_to(right, bottom - r);
    path.quad_to(right, bottom, right - r, bottom);
    path.line_to(x + r, bottom);
    path.quad_to(x, bottom, x, bottom - r);
    path.line_to(x, y + r);
    path.quad_to(x, y, x + r, y);
    path.close();
    if let Some(path) = path.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
        canvas.fill_path(&path, &paint, FillRule::Winding, transform, None);
    }
}
