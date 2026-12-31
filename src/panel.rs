use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gtk::{gdk, pango, prelude::*};
use jiff::ZonedDateTime;

use crate::config::{Appearance, ClockFormat, Placement};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Enter,
    Checking,
    Denied,
    TooLong,
}

pub struct Panel {
    pub window: gtk::Window,
    pub picture: gtk::Picture,
    time: gtk::Label,
    date: gtk::Label,
    field: gtk::Box,
    prompt: gtk::Label,
    status: gtk::Label,
}

impl Panel {
    pub fn new(appearance: &Appearance) -> Self {
        let window = gtk::Window::builder()
            .decorated(false)
            .deletable(false)
            .title("Visor")
            .build();
        window.connect_close_request(|_| gtk::glib::Propagation::Stop);
        window.add_css_class("visor-lock");
        let root = gtk::Overlay::new();
        let picture = gtk::Picture::builder()
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Cover)
            .build();
        root.set_child(Some(&picture));

        let card = gtk::Box::new(gtk::Orientation::Vertical, 4);
        card.add_css_class("visor-card");
        card.set_halign(gtk::Align::Center);
        card.set_valign(match appearance.placement {
            Placement::Top => gtk::Align::Start,
            Placement::Center => gtk::Align::Center,
            Placement::Bottom => gtk::Align::End,
        });
        card.set_margin_top(24);
        card.set_margin_bottom(24);
        card.set_margin_start(16);
        card.set_margin_end(16);

        let time = label("visor-time", appearance.font.as_deref());
        let date = label("visor-date", appearance.font.as_deref());
        let prompt = label("visor-secret", appearance.font.as_deref());
        prompt.set_hexpand(true);
        prompt.set_xalign(0.0);
        prompt.update_state(&[gtk::accessible::State::Hidden(true)]);
        prompt.set_width_chars(19);
        let status = label("visor-status", appearance.font.as_deref());
        status.set_width_chars(29);
        status.set_wrap(true);

        let field = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        field.add_css_class("visor-password");
        field.set_margin_top(18);
        let icon = gtk::Image::from_icon_name("system-lock-screen-symbolic");
        icon.add_css_class("visor-lock-icon");
        field.append(&icon);
        field.append(&prompt);
        // This field is deliberately presentation-only. GTK never receives
        // password text through an editable buffer or accessibility property.
        field.update_property(&[gtk::accessible::Property::Label("Password")]);
        card.append(&time);
        card.append(&date);
        card.append(&field);
        card.append(&status);
        root.add_overlay(&card);
        window.set_child(Some(&root));

        let panel = Self {
            window,
            picture,
            time,
            date,
            field,
            prompt,
            status,
        };
        panel.update_clock(appearance.clock_format);
        panel.update_prompt(Status::Enter, false, 0, false);
        panel
    }

    pub fn update_clock(&self, format: ClockFormat) {
        let (time, date) = clock_labels(&ZonedDateTime::now(), format);
        self.time.set_text(&time);
        self.date.set_text(&date);
    }

    pub fn update_prompt(&self, status: Status, focused: bool, count: usize, caps_lock: bool) {
        if focused {
            self.field.add_css_class("focused");
        } else {
            self.field.remove_css_class("focused");
        }
        if matches!(status, Status::Denied | Status::TooLong) {
            self.field.add_css_class("error");
        } else {
            self.field.remove_css_class("error");
        }

        if focused {
            let mut value = "•".repeat(count.min(19));
            if status != Status::Checking {
                value.push('▏');
            }
            self.prompt.set_text(&value);
        } else {
            self.prompt.set_text("Password");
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

pub fn install_theme(display: &gdk::Display, appearance: &Appearance) {
    let mut css = String::from(
        r"
        .visor-lock { background-color: @theme_bg_color; color: @theme_fg_color; }
        .visor-card {
            border-radius: 4px;
            background-color: mix(@theme_bg_color, @theme_fg_color, 0.07);
            padding: 10px 28px 20px;
        }
        .visor-time { font-size: 58px; }
        .visor-date { font-size: 17px; opacity: 0.85; }
        .visor-status { font-size: 13px; opacity: 0.85; padding-top: 5px; }
        .visor-lock-icon { color: @theme_selected_bg_color; }
        .visor-password {
            min-height: 40px;
            padding: 0 10px;
            border: 2px solid alpha(@theme_fg_color, 0.45);
            border-radius: 4px;
            background-color: @theme_bg_color;
            color: @theme_fg_color;
        }
        .visor-password.focused { border-color: @theme_selected_bg_color; }
        .visor-password.error { border-color: @error_color; }
        .visor-secret { font-size: 16px; }
        ",
    );
    if let Some(theme) = &appearance.theme {
        css.push_str(&format!(
            r"
            .visor-lock {{ background-color: {background}; color: {text}; }}
            .visor-card {{ border-radius: 22px; background-color: {card}; }}
            .visor-date, .visor-status {{ color: {muted}; opacity: 1; }}
            .visor-lock-icon {{ color: {accent}; }}
            .visor-password {{
                border-color: {muted};
                border-radius: {radius}px;
                background-color: {password};
                color: {text};
            }}
            .visor-password.focused {{ border-color: {accent}; }}
            .visor-password.error {{ border-color: {error}; }}
            ",
            background = color(theme.background),
            text = color(theme.text),
            card = color(theme.card),
            muted = color(theme.muted_text),
            accent = color(theme.accent),
            radius = theme.corner_radius,
            password = color(theme.password_background),
            error = color(theme.error),
        ));
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_data(&css);
    gtk::style_context_add_provider_for_display(
        display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn color([r, g, b, _]: [u8; 4]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn label(class: &str, font: Option<&str>) -> gtk::Label {
    let label = gtk::Label::new(None);
    label.add_css_class(class);
    label.set_ellipsize(pango::EllipsizeMode::End);
    if let Some(family) = font {
        let attributes = pango::AttrList::new();
        attributes.insert(pango::AttrString::new_family(family));
        label.set_attributes(Some(&attributes));
    }
    label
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_time_and_date_from_the_same_instant() {
        let now: ZonedDateTime = "2026-05-06T19:14:00+00:00[UTC]".parse().unwrap();
        assert_eq!(
            clock_labels(&now, ClockFormat::TwentyFour),
            ("19:14".into(), "Wednesday, May 6".into())
        );
        assert_eq!(
            clock_labels(&now, ClockFormat::Twelve),
            ("7:14 PM".into(), "Wednesday, May 6".into())
        );
    }
}
