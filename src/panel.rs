use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gtk::{gdk, prelude::*};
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

        let frame = gtk::Frame::new(None);
        frame.add_css_class("view");
        frame.set_halign(gtk::Align::Center);
        frame.set_valign(match appearance.placement {
            Placement::Top => gtk::Align::Start,
            Placement::Center => gtk::Align::Center,
            Placement::Bottom => gtk::Align::End,
        });
        frame.set_margin_top(24);
        frame.set_margin_bottom(24);
        frame.set_margin_start(16);
        frame.set_margin_end(16);

        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);

        let time = gtk::Label::new(None);
        time.add_css_class("title-1");
        let date = gtk::Label::new(None);
        let status = gtk::Label::new(None);
        status.add_css_class("dim-label");
        status.set_width_chars(29);
        status.set_wrap(true);

        // The capture-phase key controller handles input in the private buffer.
        // GTK receives only the mask characters needed to display the field.
        let field = gtk::Entry::builder()
            .editable(false)
            .can_target(false)
            .placeholder_text("Password")
            .width_chars(19)
            .build();
        field.update_state(&[gtk::accessible::State::Hidden(true)]);
        let password = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        password.update_property(&[gtk::accessible::Property::Label("Password")]);
        field.set_hexpand(true);
        password.append(&field);
        content.append(&time);
        content.append(&date);
        content.append(&password);
        content.append(&status);
        frame.set_child(Some(&content));
        root.add_overlay(&frame);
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
        self.field.set_text(&mask);

        self.status.set_text(match status {
            Status::Enter if caps_lock => "Caps Lock is on",
            Status::Enter => " ",
            Status::Checking => "Checking password…",
            Status::Denied => "Could not unlock. Try again.",
            Status::TooLong => "Password too long. Press Escape to reset.",
        });
    }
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
