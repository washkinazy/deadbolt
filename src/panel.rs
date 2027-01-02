use std::{
    fmt::Write,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gtk::{gdk, prelude::*};
use jiff::{ZonedDateTime, fmt::strtime};

use crate::config::{
    Appearance, DEFAULT_DATE_FORMAT, DEFAULT_TIME_FORMAT, Placement, TWELVE_HOUR_TIME_FORMAT,
};

const PASSWORD_LABEL: &str = "Password";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Enter,
    Checking,
    Denied,
    TooLong,
}

pub struct Panel {
    pub window: gtk::Window,
    picture: gtk::Picture,
    time: gtk::Label,
    date: gtk::Label,
    field: gtk::Entry,
    status: gtk::Label,
}

impl Panel {
    pub fn new(appearance: &Appearance) -> Self {
        let window = gtk::Window::builder()
            .decorated(false)
            .deletable(false)
            .title("Waytumbler")
            .build();
        window.connect_close_request(|_| gtk::glib::Propagation::Stop);
        let root = gtk::Overlay::new();
        let backdrop = gtk::DrawingArea::new();
        let background = window_background(&window);
        // Paint every lock-surface pixel even when there is no wallpaper.
        backdrop.set_draw_func(move |_, context, _, _| {
            context.set_source_rgb(
                f64::from(background.red()),
                f64::from(background.green()),
                f64::from(background.blue()),
            );
            let _ = context.paint();
        });
        root.set_child(Some(&backdrop));
        let picture = gtk::Picture::builder()
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Cover)
            .build();
        root.add_overlay(&picture);

        let time = gtk::Label::new(None);
        time.add_css_class("title-1");
        time.add_css_class("waytumbler-time");
        let date = gtk::Label::new(None);
        date.add_css_class("waytumbler-date");
        let clock = gtk::Box::new(gtk::Orientation::Vertical, 4);
        clock.append(&time);
        clock.append(&date);
        let status = gtk::Label::new(None);
        status.add_css_class("dim-label");
        status.set_width_chars(29);
        status.set_wrap(true);

        // The capture-phase key controller handles input in the private buffer.
        // GTK receives only the mask characters needed to display the field.
        let field = gtk::Entry::builder()
            .editable(false)
            .can_target(false)
            .width_chars(19)
            .xalign(0.5)
            .build();
        field.add_css_class("waytumbler-entry");
        field.update_state(&[gtk::accessible::State::Hidden(true)]);
        let password = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        password.update_property(&[gtk::accessible::Property::Label(PASSWORD_LABEL)]);
        field.set_hexpand(true);
        password.append(&field);
        let unlock = gtk::Box::new(gtk::Orientation::Vertical, 4);
        // Match the status area's height above the entry to keep it centered.
        let spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let group = gtk::SizeGroup::new(gtk::SizeGroupMode::Vertical);
        group.add_widget(&spacer);
        group.add_widget(&status);
        unlock.append(&spacer);
        unlock.append(&password);
        unlock.append(&status);

        clock.set_overflow(gtk::Overflow::Hidden);
        unlock.set_overflow(gtk::Overflow::Hidden);
        root.add_overlay(&clock);
        root.add_overlay(&unlock);
        position_panels(&root, &clock, &unlock, appearance);
        window.set_child(Some(&root));
        GtkWindowExt::set_focus(&window, Some(&field));

        let panel = Self {
            window,
            picture,
            time,
            date,
            field,
            status,
        };
        panel.update_clock(appearance);
        panel.update_prompt(Status::Enter, false, 0, false);
        panel
    }

    pub fn set_wallpaper(&self, texture: &gdk::MemoryTexture) {
        self.picture.set_paintable(Some(texture));
        self.window.add_css_class("waytumbler-wallpaper");
    }

    pub fn update_clock(&self, appearance: &Appearance) {
        let (time, date) = clock_labels(
            &ZonedDateTime::now(),
            &appearance.time_format,
            &appearance.date_format,
        );
        if self.time.text().as_str() != time {
            self.time.set_text(&time);
        }
        if self.date.text().as_str() != date {
            self.date.set_text(&date);
        }
    }

    pub fn update_prompt(&self, status: Status, focused: bool, count: usize, caps_lock: bool) {
        let placeholder = if focused { "" } else { PASSWORD_LABEL };
        if self.field.placeholder_text().as_deref().unwrap_or_default() != placeholder {
            self.field.set_placeholder_text(Some(placeholder));
        }

        if matches!(status, Status::Denied | Status::TooLong) {
            self.field.add_css_class("error");
        } else {
            self.field.remove_css_class("error");
        }

        let mask = if focused {
            "•".repeat(count.min(19))
        } else {
            String::new()
        };
        if self.field.text().as_str() != mask {
            self.field.set_text(&mask);
            self.field.set_position(-1);
        }

        self.status.set_text(match status {
            Status::Enter if caps_lock => "Caps Lock is on",
            Status::Enter => " ",
            Status::Checking => "Checking password…",
            Status::Denied => "Could not unlock. Try again.",
            Status::TooLong => "Password too long. Press Escape to reset.",
        });
    }
}

const PANEL_MARGIN: i32 = 16;
const PANEL_GAP: i32 = 12;

pub fn install_styles(display: &gdk::Display, appearance: &Appearance) {
    // Wallpaper labels need contrast independent of the theme's window color.
    let mut css = String::from(
        ".waytumbler-wallpaper label {
            color: white;
            text-shadow: 0 1px 3px black, 0 0 3px black;
        }",
    );
    if let Some(points) = appearance.clock_font_size.filter(|&size| size > 0) {
        let points = points.min(144);
        let date_points = f32::from(points) * 0.6;
        let _ = write!(
            css,
            ".waytumbler-time {{ font-size: {points}pt; }}\n.waytumbler-date {{ font-size: {date_points}pt; }}\n"
        );
    }
    if let Some(points) = appearance.password_font_size.filter(|&size| size > 0) {
        let points = points.min(144);
        let _ = writeln!(
            css,
            ".waytumbler-entry, .waytumbler-entry text {{ font-size: {points}pt; }}"
        );
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_data(&css);
    gtk::style_context_add_provider_for_display(
        display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn position_panels(
    overlay: &gtk::Overlay,
    clock: &gtk::Box,
    unlock: &gtk::Box,
    appearance: &Appearance,
) {
    let clock = clock.downgrade();
    let unlock = unlock.downgrade();
    let clock_placement = appearance.clock_placement;
    let password_placement = appearance.placement;
    overlay.connect_get_child_position(move |overlay, child| {
        let clock = clock.upgrade()?;
        let unlock = unlock.upgrade()?;
        let is_clock = child == clock.upcast_ref::<gtk::Widget>();
        if !is_clock && child != unlock.upcast_ref::<gtk::Widget>() {
            return None;
        }

        let width = overlay.width();
        let height = overlay.height();
        let available_width = (width - 2 * PANEL_MARGIN).max(1);
        let measure = |panel: &gtk::Box| {
            let width = panel.measure(gtk::Orientation::Horizontal, -1).1;
            let width = width.min(available_width);
            let height = panel.measure(gtk::Orientation::Vertical, width).1;
            (width, height)
        };
        let (clock_width, clock_height) = measure(&clock);
        let (password_width, password_height) = measure(&unlock);
        let password_height = password_height.min(height);
        let clock_height = clock_height.min(height - password_height);
        let (clock_y, password_y) = panel_positions(
            height,
            clock_height,
            password_height,
            clock_placement,
            password_placement,
        );
        let (width_request, height_request, y) = if is_clock {
            (clock_width, clock_height, clock_y)
        } else {
            (password_width, password_height, password_y)
        };
        Some(gdk::Rectangle::new(
            (width - width_request) / 2,
            y,
            width_request,
            height_request,
        ))
    });
}

fn panel_positions(
    height: i32,
    clock_height: i32,
    password_height: i32,
    clock_placement: Placement,
    password_placement: Placement,
) -> (i32, i32) {
    let anchor = |placement| {
        let percent = match placement {
            Placement::Top => 28,
            Placement::Center => 50,
            Placement::Bottom => 72,
        };
        height * percent / 100
    };
    let clock_anchor = anchor(clock_placement);
    let password_anchor = anchor(password_placement);
    let mut clock_y = (clock_anchor - clock_height / 2).clamp(0, height - clock_height);
    let mut password_y = (password_anchor - password_height / 2).clamp(0, height - password_height);
    let gap = PANEL_GAP.min(height - clock_height - password_height);
    if clock_anchor <= password_anchor {
        clock_y = clock_y.min((password_y - clock_height - gap).max(0));
        password_y = password_y.max(clock_y + clock_height + gap);
    } else {
        clock_y = clock_y.max((password_y + password_height + gap).min(height - clock_height));
        password_y = password_y.min(clock_y - password_height - gap);
    }
    (clock_y, password_y)
}

#[allow(deprecated, reason = "GTK has no replacement for named color lookup")]
fn window_background(window: &gtk::Window) -> gdk::RGBA {
    let style = window.style_context();
    style
        .lookup_color("window_bg_color")
        .or_else(|| style.lookup_color("theme_bg_color"))
        .or_else(|| style.lookup_color("view_bg_color"))
        .unwrap_or(gdk::RGBA::BLACK)
}

fn clock_labels(now: &ZonedDateTime, time_format: &str, date_format: &str) -> (String, String) {
    (
        strtime::format(time_format, now)
            .unwrap_or_else(|_| now.strftime(DEFAULT_TIME_FORMAT).to_string()),
        strtime::format(date_format, now)
            .unwrap_or_else(|_| now.strftime(DEFAULT_DATE_FORMAT).to_string()),
    )
}

pub fn clock_delay(appearance: &Appearance) -> Duration {
    let interval = if matches!(
        appearance.time_format.as_str(),
        DEFAULT_TIME_FORMAT | TWELVE_HOUR_TIME_FORMAT
    ) && appearance.date_format == DEFAULT_DATE_FORMAT
    {
        60
    } else {
        1
    };
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Duration::from_secs(interval - elapsed.as_secs() % interval)
        - Duration::from_nanos(u64::from(elapsed.subsec_nanos()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a private GTK display"]
    fn places_the_password_caret_after_the_visible_mask() {
        gtk::init().unwrap();
        let panel = Panel::new(&Appearance::default());
        assert_eq!(
            panel.field.placeholder_text().as_deref(),
            Some(PASSWORD_LABEL)
        );
        for (status, count, focused, expected, placeholder) in [
            (Status::Enter, 0, true, 0, ""),
            (Status::Enter, 1, true, 1, ""),
            (Status::Enter, 4, true, 4, ""),
            (Status::Enter, 3, true, 3, ""),
            (Status::Enter, 24, true, 19, ""),
            (Status::Checking, 0, true, 0, ""),
            (Status::Denied, 0, true, 0, ""),
            (Status::Enter, 1, true, 1, ""),
            (Status::Enter, 1, false, 0, PASSWORD_LABEL),
        ] {
            panel.update_prompt(status, focused, count, false);
            assert_eq!(panel.field.text().as_str(), "•".repeat(expected));
            assert_eq!(panel.field.position(), expected as i32);
            assert_eq!(panel.field.placeholder_text().as_deref(), Some(placeholder));
        }
        assert!(!panel.field.is_editable());
    }

    #[test]
    fn places_the_clock_above_a_centered_password_by_default() {
        assert_eq!(
            panel_positions(720, 70, 94, Placement::Top, Placement::Center),
            (166, 313)
        );
    }

    #[test]
    fn keeps_panels_in_bounds_and_separate_when_their_positions_collide() {
        for clock in [Placement::Top, Placement::Center, Placement::Bottom] {
            for password in [Placement::Top, Placement::Center, Placement::Bottom] {
                let (clock_y, password_y) = panel_positions(300, 140, 150, clock, password);
                assert!(clock_y >= 0 && clock_y + 140 <= 300);
                assert!(password_y >= 0 && password_y + 150 <= 300);
                assert!(clock_y + 140 <= password_y || password_y + 150 <= clock_y);
                if clock == password {
                    assert!(clock_y < password_y);
                }
            }
        }
    }

    #[test]
    fn formats_time_and_date_from_the_same_instant() {
        let now: ZonedDateTime = "2026-05-06T19:14:00+00:00[UTC]".parse().unwrap();
        assert_eq!(
            clock_labels(&now, DEFAULT_TIME_FORMAT, DEFAULT_DATE_FORMAT),
            ("19:14".into(), "Wednesday, May 6".into())
        );
        assert_eq!(
            clock_labels(&now, TWELVE_HOUR_TIME_FORMAT, DEFAULT_DATE_FORMAT),
            ("7:14 PM".into(), "Wednesday, May 6".into())
        );
        assert_eq!(
            clock_labels(&now, "%H:%M:%S", "%Y-%m-%d"),
            ("19:14:00".into(), "2026-05-06".into())
        );
        assert_eq!(
            clock_labels(&now, "%!", "%!"),
            ("19:14".into(), "Wednesday, May 6".into())
        );
    }
}
