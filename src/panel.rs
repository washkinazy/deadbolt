use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use jiff::ZonedDateTime;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::config::{Appearance, ClockFormat, Placement};

const CARD_WIDTH: f32 = 352.0;
const CARD_HEIGHT: f32 = 226.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Enter,
    Checking,
    Denied,
    TooLong,
}

pub struct Prompt {
    pub status: Status,
    pub focused: bool,
    pub count: usize,
    pub caps_lock: bool,
}

pub struct Panel {
    appearance: Appearance,
    family: Option<String>,
    fonts: FontSystem,
    glyphs: SwashCache,
    time: String,
    date: String,
}

impl Panel {
    pub fn new(appearance: Appearance) -> Self {
        let fonts = FontSystem::new();
        let family = appearance.font.as_ref().and_then(|name| {
            fonts
                .db()
                .faces()
                .flat_map(|face| &face.families)
                .find(|(family, _)| family.eq_ignore_ascii_case(name))
                .map(|(family, _)| family.clone())
        });
        let (time, date) = clock_labels(&ZonedDateTime::now(), appearance.clock_format);
        Self {
            appearance,
            family,
            fonts,
            glyphs: SwashCache::new(),
            time,
            date,
        }
    }

    pub fn background(&self) -> [u8; 4] {
        self.appearance.theme.background
    }

    pub fn refresh_clock(&mut self) -> bool {
        let (time, date) = clock_labels(&ZonedDateTime::now(), self.appearance.clock_format);
        if time == self.time && date == self.date {
            return false;
        }
        self.time = time;
        self.date = date;
        true
    }

    pub fn draw(&mut self, canvas: &mut [u8], size: (u32, u32), scale: u32, prompt: Prompt) {
        let (width, _) = size;
        let layout = Layout::new(size, scale, self.appearance.placement);
        let Some(mut card) = Pixmap::new(layout.width, layout.height) else {
            return;
        };
        let transform = Transform::from_scale(layout.factor, layout.factor);
        let theme = &self.appearance.theme;
        rounded(
            &mut card,
            [0.0, 0.0, CARD_WIDTH, CARD_HEIGHT],
            22.0,
            theme.card,
            transform,
        );

        let field = [28.0, 138.0, CARD_WIDTH - 56.0, 44.0];
        let field_outline = if matches!(prompt.status, Status::Denied | Status::TooLong) {
            theme.error
        } else if prompt.focused {
            theme.accent
        } else {
            theme.muted_text
        };
        let border = if prompt.focused { 2.0 } else { 1.0 };
        rounded(
            &mut card,
            field,
            theme.corner_radius,
            field_outline,
            transform,
        );
        rounded(
            &mut card,
            [
                field[0] + border,
                field[1] + border,
                field[2] - 2.0 * border,
                field[3] - 2.0 * border,
            ],
            (theme.corner_radius - border).max(0.0),
            theme.password_background,
            transform,
        );
        lock_icon(&mut card, theme.accent, transform);

        let footer = match prompt.status {
            Status::Enter if prompt.caps_lock => "Caps Lock is on",
            Status::Enter => "",
            Status::Checking => "Checking password…",
            Status::Denied => "Could not unlock. Try again.",
            Status::TooLong => "Password too long. Press Escape to reset.",
        };
        let (text, muted) = (theme.text, theme.muted_text);
        let (time, date) = (&self.time, &self.date);
        let mut labels = Labels {
            fonts: &mut self.fonts,
            glyphs: &mut self.glyphs,
            family: self
                .family
                .as_deref()
                .map_or(Family::SansSerif, Family::Name),
            scale: layout.factor,
        };
        labels.draw(&mut card, time, TextLine::centered(13.0, 58.0, text));
        labels.draw(&mut card, date, TextLine::centered(91.0, 17.0, muted));
        let field_text = match (prompt.focused, prompt.count) {
            (false, _) => "Password".to_owned(),
            (true, count) => "•".repeat(count.min(19)),
        };
        let end = labels.draw(
            &mut card,
            &field_text,
            TextLine {
                x: Some(62.0),
                y: 150.0,
                size: 16.0,
                color: text,
                weight: if prompt.focused {
                    Weight::SEMIBOLD
                } else {
                    Weight::NORMAL
                },
            },
        );
        if prompt.focused && prompt.status != Status::Checking {
            let caret_x = if prompt.count == 0 {
                62.0
            } else {
                (end + 3.0).min(CARD_WIDTH - 40.0)
            };
            rounded(
                &mut card,
                [caret_x, 151.0, 2.0, 18.0],
                1.0,
                field_outline,
                transform,
            );
        }
        if !footer.is_empty() {
            labels.draw(&mut card, footer, TextLine::centered(193.0, 13.0, muted));
        }

        let row_bytes = layout.width as usize * 4;
        let stride = width as usize * 4;
        for (index, line) in card.data().chunks_exact(row_bytes).enumerate() {
            let start = (layout.top as usize + index) * stride + layout.left as usize * 4;
            let target = &mut canvas[start..start + row_bytes];
            for (dst, rgba) in target
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(line.as_chunks::<4>().0)
            {
                if rgba[3] == 0 {
                    continue;
                }
                let [_, r, g, b] = u32::from_ne_bytes(*dst).to_be_bytes();
                let [r, g, b] = blend([r, g, b], [rgba[0], rgba[1], rgba[2]], rgba[3]);
                *dst = u32::from_be_bytes([0, r, g, b]).to_ne_bytes();
            }
        }
    }
}

fn clock_labels(now: &ZonedDateTime, format: ClockFormat) -> (String, String) {
    let time = match format {
        ClockFormat::Twelve => "%-I:%M %p",
        ClockFormat::TwentyFour => "%H:%M",
    };
    (
        now.strftime(time).to_string(),
        now.strftime("%A, %B %-d").to_string(),
    )
}

pub fn clock_delay() -> Duration {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Duration::from_secs(60 - elapsed.as_secs() % 60)
        - Duration::from_nanos(u64::from(elapsed.subsec_nanos()))
}

struct Layout {
    width: u32,
    height: u32,
    left: u32,
    top: u32,
    factor: f32,
}

impl Layout {
    fn new((width, height): (u32, u32), scale: u32, placement: Placement) -> Self {
        let factor = (scale as f32)
            .min(width as f32 / (CARD_WIDTH + 32.0))
            .min(height as f32 / (CARD_HEIGHT + 48.0));
        let card_width = (CARD_WIDTH * factor).ceil() as u32;
        let card_height = (CARD_HEIGHT * factor).ceil() as u32;
        let remaining = height.saturating_sub(card_height);
        let inset = ((24.0 * factor).round() as u32).min(remaining / 2);
        Self {
            width: card_width,
            height: card_height,
            left: width.saturating_sub(card_width) / 2,
            top: match placement {
                Placement::Top => inset,
                Placement::Center => remaining / 2,
                Placement::Bottom => remaining - inset,
            },
            factor,
        }
    }
}

struct TextLine {
    x: Option<f32>,
    y: f32,
    size: f32,
    color: [u8; 4],
    weight: Weight,
}

impl TextLine {
    fn centered(y: f32, size: f32, color: [u8; 4]) -> Self {
        Self {
            x: None,
            y,
            size,
            color,
            weight: Weight::SEMIBOLD,
        }
    }
}

struct Labels<'a> {
    fonts: &'a mut FontSystem,
    glyphs: &'a mut SwashCache,
    family: Family<'a>,
    scale: f32,
}

impl Labels<'_> {
    fn draw(&mut self, card: &mut Pixmap, text: &str, line: TextLine) -> f32 {
        let size = (line.size * self.scale).max(1.0);
        let mut buffer = Buffer::new(self.fonts, Metrics::new(size, size * 1.15));
        buffer.set_text(
            text,
            &Attrs::new().family(self.family).weight(line.weight),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(self.fonts, false);
        let width = card.width() as i32;
        let height = card.height() as i32;
        let text_width = buffer.layout_runs().next().map_or(0.0, |run| run.line_w);
        let origin_x = line.x.map_or_else(
            || ((width as f32 - text_width) / 2.0).round(),
            |x| x * self.scale,
        ) as i32;
        let origin_y = (line.y * self.scale).round() as i32;
        let text_right = width - (line.x.map_or(8.0, |_| 38.0) * self.scale) as i32;
        let data = card.data_mut();
        let [r, g, b, a] = line.color;
        buffer.draw(
            self.fonts,
            self.glyphs,
            Color::rgba(r, g, b, a),
            |x, y, _, _, ink| {
                let x = origin_x + x;
                let y = origin_y + y;
                if (0..text_right).contains(&x) && (0..height).contains(&y) {
                    let start = ((y * width + x) * 4) as usize;
                    let pixel = &mut data[start..start + 4];
                    let alpha = ink.a();
                    let [r, g, b] = blend(
                        [pixel[0], pixel[1], pixel[2]],
                        [ink.r(), ink.g(), ink.b()].map(|channel| attenuate(channel, alpha)),
                        alpha,
                    );
                    pixel.copy_from_slice(&[r, g, b, alpha + attenuate(pixel[3], 255 - alpha)]);
                }
            },
        );
        (origin_x as f32 + text_width) / self.scale
    }
}

fn attenuate(channel: u8, alpha: u8) -> u8 {
    ((u16::from(channel) * u16::from(alpha) + 127) / 255) as u8
}

fn blend(background: [u8; 3], ink: [u8; 3], alpha: u8) -> [u8; 3] {
    std::array::from_fn(|i| ink[i] + attenuate(background[i], 255 - alpha))
}

fn lock_icon(canvas: &mut Pixmap, color: [u8; 4], transform: Transform) {
    let mut shackle = PathBuilder::new();
    shackle.move_to(41.0, 158.0);
    shackle.line_to(41.0, 156.0);
    shackle.cubic_to(41.0, 150.0, 49.0, 150.0, 49.0, 156.0);
    shackle.line_to(49.0, 158.0);
    if let Some(shackle) = shackle.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
        let stroke = Stroke {
            width: 1.5,
            ..Stroke::default()
        };
        canvas.stroke_path(&shackle, &paint, &stroke, transform, None);
    }
    rounded(canvas, [38.0, 157.0, 14.0, 11.0], 2.0, color, transform);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_time_and_date_from_the_same_instant() {
        let now: ZonedDateTime = "2026-01-04T00:09:00+00:00[UTC]".parse().unwrap();
        assert_eq!(
            clock_labels(&now, ClockFormat::TwentyFour),
            ("00:09".into(), "Sunday, January 4".into())
        );
        assert_eq!(
            clock_labels(&now, ClockFormat::Twelve),
            ("12:09 AM".into(), "Sunday, January 4".into())
        );
    }

    #[test]
    fn places_the_whole_card() {
        let size = (1920, 1080);
        let top = Layout::new(size, 1, Placement::Top);
        let center = Layout::new(size, 1, Placement::Center);
        let bottom = Layout::new(size, 1, Placement::Bottom);
        assert_eq!(top.left, center.left);
        assert_eq!(center.left, bottom.left);
        assert_eq!(top.top, 24);
        assert_eq!(center.top, (1080 - center.height) / 2);
        assert_eq!(bottom.top, 1080 - bottom.height - 24);
        let small = Layout::new((60, 40), 4, Placement::Bottom);
        assert!(small.left + small.width <= 60 && small.top + small.height <= 40);
    }
}
