use std::{
    cell::RefCell,
    env,
    ffi::OsStr,
    io::{self, Write},
    os::fd::AsRawFd,
    rc::Rc,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use gtk::{gdk, glib, glib::translate::IntoGlib, prelude::*};
use gtk4_session_lock::Instance;
use xkbcommon::xkb::{self, compose};

use crate::{
    auth::{PASSWORD_CAPACITY, Password, Policy, wipe_text},
    config::Appearance,
    panel::{self, Panel, Status},
    session::{Claim, READY, ReadySocket},
    wallpaper,
};

const RETRY_DELAY: Duration = Duration::from_millis(800);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Pending,
    Confirmed,
    Unlocking,
    Ended,
}

struct State {
    phase: Phase,
    error: Option<&'static str>,
    claim: Claim,
    ready: Option<(ReadySocket, glib::SourceId)>,
    auth: Policy,
    auth_send: mpsc::Sender<bool>,
    auth_receive: mpsc::Receiver<bool>,
    password: Password,
    compose: Option<compose::State>,
    status: Status,
    retry_at: Instant,
    focus: Option<gdk::Monitor>,
    enter_down: bool,
    caps_lock: bool,
    appearance: Appearance,
    panels: Vec<(gdk::Monitor, Panel)>,
    wallpaper: Option<gdk::MemoryTexture>,
    wallpaper_receive: mpsc::Receiver<wallpaper::Wallpaper>,
    next_clock: Instant,
}

pub fn run(auth: Policy, claim: Claim) -> Result<()> {
    claim.verify_display()?;
    gdk::set_allowed_backends("wayland");
    gtk::init().context("initialize GTK on Wayland")?;
    claim.verify_display()?;
    let display = gdk::Display::default().context("open the Wayland display")?;
    ensure!(
        gtk4_session_lock::is_supported(),
        "the compositor does not support the Wayland session-lock protocol"
    );

    let appearance = Appearance::load();
    panel::install_styles(&display, &appearance);
    let (wallpaper_send, wallpaper_receive) = mpsc::channel();
    let wallpaper_dim = appearance.wallpaper_dim;
    if let Some(path) = appearance.wallpaper.clone()
        && let Err(error) = thread::Builder::new()
            .name("waytumbler-wallpaper".into())
            .spawn(move || match wallpaper::load(&path, wallpaper_dim) {
                Ok(image) => {
                    let _ = wallpaper_send.send(image);
                }
                Err(error) => eprintln!("waytumbler: load wallpaper. {error:#}"),
            })
    {
        eprintln!("waytumbler: start wallpaper worker. {error}");
    }
    let (auth_send, auth_receive) = mpsc::channel();
    let state = Rc::new(RefCell::new(State {
        phase: Phase::Pending,
        error: None,
        claim,
        ready: None,
        auth,
        auth_send,
        auth_receive,
        password: Password::default(),
        compose: password_compose(),
        status: Status::Enter,
        retry_at: Instant::now(),
        focus: None,
        enter_down: false,
        caps_lock: false,
        next_clock: Instant::now() + panel::clock_delay(&appearance),
        appearance,
        panels: Vec::new(),
        wallpaper: None,
        wallpaper_receive,
    }));
    let main_loop = glib::MainLoop::new(None, false);
    let lock = Instance::new();

    let owner = Rc::downgrade(&state);
    lock.connect_monitor(move |lock, monitor| {
        if let Some(state) = owner.upgrade() {
            add_panel(&state, lock, monitor);
        }
    });
    let owner = Rc::downgrade(&state);
    lock.connect_locked(move |_| {
        if let Some(state) = owner.upgrade() {
            confirm(&state);
        }
    });
    let owner = Rc::downgrade(&state);
    let stopped = main_loop.clone();
    lock.connect_failed(move |_| {
        if let Some(state) = owner.upgrade() {
            state
                .borrow_mut()
                .end(Some("the compositor declined the Waytumbler lock"));
        }
        stopped.quit();
    });
    let owner = Rc::downgrade(&state);
    let stopped = main_loop.clone();
    lock.connect_unlocked(move |_| {
        if let Some(state) = owner.upgrade() {
            let mut state = state.borrow_mut();
            if state.phase != Phase::Unlocking {
                state.end(Some("the compositor revoked the Waytumbler lock"));
                stopped.quit();
            }
        }
    });

    ensure!(lock.lock(), "the compositor declined the Waytumbler lock");
    let owner = Rc::downgrade(&state);
    let weak_lock = lock.downgrade();
    let stopped = main_loop.clone();
    let timer = glib::timeout_add_local_full(
        Duration::from_millis(50),
        glib::Priority::DEFAULT_IDLE,
        move || {
            if let (Some(state), Some(lock)) = (owner.upgrade(), weak_lock.upgrade()) {
                let removed = state.borrow_mut().take_invalid_panels();
                drop(removed);
                let authenticated = state.borrow_mut().tick();
                if authenticated && lock.is_locked() {
                    // Mark first, then call into GTK. The library reports our own
                    // unlocked signal synchronously before sending the request.
                    state.borrow_mut().begin_unlock();
                    lock.unlock(); // The library roundtrips before returning.
                    state.borrow_mut().end(None);
                    stopped.quit();
                }
            }
            glib::ControlFlow::Continue
        },
    );
    if state.borrow().phase != Phase::Ended {
        main_loop.run();
    }
    timer.remove();
    let error = state.borrow().error;
    ensure!(error.is_none(), "{}", error.unwrap_or_default());
    Ok(())
}

fn confirm(state: &Rc<RefCell<State>>) {
    if state.borrow().phase != Phase::Pending {
        return;
    }
    state.borrow_mut().phase = Phase::Confirmed;
    let socket = {
        let state = state.borrow();
        state
            .claim
            .verify_display()
            .and_then(|()| state.claim.confirmed())
    };
    let socket = match socket {
        Ok(socket) => socket,
        Err(error) => {
            // Keep a confirmed lock usable. A readiness failure prevents
            // Vigil from suspending without a verified lock notification.
            crate::session::report_startup_error(&error);
            eprintln!("waytumbler: publish confirmation. {error:#}");
            return;
        }
    };
    let owner = Rc::downgrade(state);
    let source = glib::source::unix_fd_add_local_full(
        socket.listener.as_raw_fd(),
        glib::Priority::DEFAULT_IDLE,
        glib::IOCondition::IN,
        move |_, _| {
            let Some(state) = owner.upgrade() else {
                return glib::ControlFlow::Continue;
            };
            let state = state.borrow();
            if let Some((socket, _)) = &state.ready {
                for _ in 0..32 {
                    match socket.listener.accept() {
                        Ok((mut stream, _)) => {
                            if state.phase == Phase::Confirmed
                                && state.claim.verify_display().is_ok()
                                && stream.set_nonblocking(true).is_ok()
                            {
                                let _ = stream.write_all(&[READY]);
                            }
                        }
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            }
            glib::ControlFlow::Continue
        },
    );
    state.borrow_mut().ready = Some((socket, source));
}

fn add_panel(state: &Rc<RefCell<State>>, lock: &Instance, monitor: &gdk::Monitor) {
    let panel = {
        let state = state.borrow();
        if !matches!(state.phase, Phase::Pending | Phase::Confirmed)
            || state.panels.iter().any(|(item, _)| item == monitor)
        {
            return;
        }
        let panel = Panel::new(&state.appearance);
        if let Some(wallpaper) = &state.wallpaper {
            panel.set_wallpaper(wallpaper);
        }
        panel
    };

    let owner = Rc::downgrade(state);
    let output = monitor.clone();
    panel.window.connect_is_active_notify(move |window| {
        if let Some(state) = owner.upgrade() {
            let mut state = state.borrow_mut();
            if window.is_active() {
                state.focus(&output);
                state.refresh_caps(window);
            } else if state.focus.as_ref() == Some(&output) {
                state.clear_focus();
            }
            state.redraw();
        }
    });

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let owner = Rc::downgrade(state);
    let output = monitor.clone();
    let window = panel.window.downgrade();
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        if let (Some(state), Some(window)) = (owner.upgrade(), window.upgrade()) {
            let mut state = state.borrow_mut();
            if window.is_active() {
                state.focus(&output);
                state.key_pressed(key, modifiers);
                state.redraw();
            }
        }
        glib::Propagation::Stop
    });
    let owner = Rc::downgrade(state);
    keys.connect_key_released(move |_, key, _, _| {
        if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter)
            && let Some(state) = owner.upgrade()
        {
            state.borrow_mut().enter_down = false;
        }
    });
    let owner = Rc::downgrade(state);
    let output = monitor.clone();
    keys.connect_modifiers(move |_, modifiers| {
        if let Some(state) = owner.upgrade() {
            let mut state = state.borrow_mut();
            if state.focus.as_ref() == Some(&output) {
                state.caps_lock = modifiers.contains(gdk::ModifierType::LOCK_MASK);
                state.redraw();
            }
        }
        glib::Propagation::Proceed
    });
    panel.window.add_controller(keys);

    let window = panel.window.clone();
    state.borrow_mut().panels.push((monitor.clone(), panel));
    lock.assign_window_to_monitor(&window, monitor);
}

impl State {
    fn end(&mut self, error: Option<&'static str>) {
        self.phase = Phase::Ended;
        self.error = error;
        self.password.clear();
        self.reset_compose();
        self.remove_ready();
    }

    fn remove_ready(&mut self) {
        if let Some((socket, source)) = self.ready.take() {
            source.remove();
            drop(socket);
        }
    }

    fn begin_unlock(&mut self) {
        self.phase = Phase::Unlocking;
        self.remove_ready();
    }

    fn focus(&mut self, monitor: &gdk::Monitor) {
        if self.focus.as_ref() != Some(monitor) {
            self.clear_focus();
            self.focus = Some(monitor.clone());
        }
    }

    fn clear_focus(&mut self) {
        self.focus = None;
        self.caps_lock = false;
        self.enter_down = false;
        self.password.clear();
        self.reset_compose();
        if self.status != Status::Checking {
            self.status = Status::Enter;
        }
    }

    fn refresh_caps(&mut self, window: &gtk::Window) {
        self.caps_lock = WidgetExt::display(window)
            .default_seat()
            .and_then(|seat| seat.keyboard())
            .is_some_and(|keyboard| keyboard.is_caps_locked());
    }

    fn redraw(&self) {
        for (monitor, panel) in &self.panels {
            let focused = self.focus.as_ref() == Some(monitor);
            panel.update_prompt(
                self.status,
                focused,
                if focused {
                    self.password.len_chars()
                } else {
                    0
                },
                focused && self.caps_lock,
            );
        }
    }

    fn key_pressed(&mut self, key: gdk::Key, modifiers: gdk::ModifierType) {
        if self.phase != Phase::Confirmed || self.status == Status::Checking {
            return;
        }
        self.caps_lock = modifiers.contains(gdk::ModifierType::LOCK_MASK);
        match key {
            gdk::Key::Return | gdk::Key::KP_Enter => {
                if !std::mem::replace(&mut self.enter_down, true) {
                    self.attempt_auth();
                }
            }
            gdk::Key::Escape => {
                self.reset_compose();
                self.password.clear();
                self.status = Status::Enter;
            }
            gdk::Key::BackSpace => {
                self.reset_compose();
                self.password.pop();
                self.status = Status::Enter;
            }
            _ => {
                let blocked = gdk::ModifierType::CONTROL_MASK
                    | gdk::ModifierType::SUPER_MASK
                    | gdk::ModifierType::META_MASK
                    | gdk::ModifierType::ALT_MASK;
                if self.status != Status::TooLong && !modifiers.intersects(blocked) {
                    self.type_password_key(key);
                }
            }
        }
    }

    fn type_password_key(&mut self, key: gdk::Key) {
        let mut bytes = [0; PASSWORD_CAPACITY];
        let composition = self.compose.as_mut().map_or(Composition::Plain, |compose| {
            composed_text(compose, key, &mut bytes)
        });
        match composition {
            Composition::Text(length) => {
                if let Ok(text) = std::str::from_utf8(&bytes[..length]) {
                    self.push_text(text);
                }
            }
            Composition::TooLong => {
                self.password.clear();
                self.status = Status::TooLong;
            }
            Composition::Pending => {}
            Composition::Plain => {
                if let Some(character) = key.to_unicode()
                    && !character.is_control()
                {
                    self.push_text(character.encode_utf8(&mut bytes));
                }
            }
        }
        wipe_text(&mut bytes);
    }

    fn push_text(&mut self, text: &str) {
        self.status = if self.password.push(text) {
            Status::Enter
        } else {
            self.password.clear();
            Status::TooLong
        };
    }

    fn reset_compose(&mut self) {
        if let Some(compose) = self.compose.as_mut() {
            compose.reset();
        }
    }

    fn attempt_auth(&mut self) {
        if self.password.is_empty()
            || self.status == Status::TooLong
            || Instant::now() < self.retry_at
        {
            return;
        }
        self.reset_compose();
        let password = std::mem::take(&mut self.password);
        let auth = self.auth.clone();
        let sender = self.auth_send.clone();
        self.status = Status::Checking;
        if let Err(error) = thread::Builder::new()
            .name("waytumbler-pam".into())
            .spawn(move || {
                let _ = sender.send(auth.authenticate(password));
            })
        {
            eprintln!("waytumbler: start PAM worker. {error}");
            self.deny();
        }
    }

    fn deny(&mut self) {
        self.retry_at = Instant::now() + RETRY_DELAY;
        self.status = Status::Denied;
        self.redraw();
    }

    fn take_invalid_panels(&mut self) -> Vec<(gdk::Monitor, Panel)> {
        let mut removed = Vec::new();
        let mut index = 0;
        while index < self.panels.len() {
            if self.panels[index].0.is_valid() {
                index += 1;
            } else {
                removed.push(self.panels.swap_remove(index));
            }
        }
        removed
    }

    fn tick(&mut self) -> bool {
        if let Some(monitor) = &self.focus
            && !monitor.is_valid()
        {
            self.clear_focus();
            self.redraw();
        }
        if let Ok(image) = self.wallpaper_receive.try_recv() {
            let (width, height) = image.dimensions();
            let texture = gdk::MemoryTexture::new(
                width as i32,
                height as i32,
                gdk::MemoryFormat::R8g8b8a8,
                &glib::Bytes::from_owned(image.into_raw()),
                width as usize * 4,
            );
            for (_, panel) in &self.panels {
                panel.set_wallpaper(&texture);
            }
            self.wallpaper = Some(texture);
        }
        if Instant::now() >= self.next_clock {
            self.next_clock = Instant::now() + panel::clock_delay(&self.appearance);
            for (_, panel) in &self.panels {
                panel.update_clock(&self.appearance);
            }
        }
        if let Ok(success) = self.auth_receive.try_recv()
            && self.phase == Phase::Confirmed
            && self.status == Status::Checking
        {
            if success {
                return true;
            }
            self.deny();
        }
        false
    }
}

fn password_compose() -> Option<compose::State> {
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .find_map(|key| env::var_os(key).filter(|value| !value.is_empty()));
    make_compose(locale.as_deref().unwrap_or(OsStr::new("C")))
}

fn make_compose(locale: &OsStr) -> Option<compose::State> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let table =
        compose::Table::new_from_locale(&context, locale, compose::COMPILE_NO_FLAGS).ok()?;
    Some(compose::State::new(&table, compose::STATE_NO_FLAGS))
}

#[derive(Debug, PartialEq, Eq)]
enum Composition {
    Plain,
    Pending,
    Text(usize),
    TooLong,
}

fn composed_text(compose: &mut compose::State, key: gdk::Key, bytes: &mut [u8]) -> Composition {
    if compose.feed(xkb::Keysym::new(key.into_glib())) == compose::FeedResult::Ignored {
        return Composition::Pending;
    }
    match compose.status() {
        compose::Status::Nothing => Composition::Plain,
        compose::Status::Composing => Composition::Pending,
        compose::Status::Composed => {
            let length = read_composition(compose, bytes);
            compose.reset();
            match usize::try_from(length) {
                Ok(0) | Err(_) => Composition::Pending,
                Ok(length) if length < bytes.len() => Composition::Text(length),
                Ok(_) => Composition::TooLong,
            }
        }
        compose::Status::Cancelled => {
            compose.reset();
            Composition::Pending
        }
    }
}

#[allow(unsafe_code)]
fn read_composition(compose: &mut compose::State, bytes: &mut [u8]) -> i32 {
    // SAFETY: The live compose state is exclusively borrowed. The writable
    // output slice is valid for the entire call and is wiped by the caller.
    // xkbcommon reports the required byte length when it truncates output.
    unsafe {
        xkb::ffi::compose::xkb_compose_state_get_utf8(
            compose.get_raw_ptr(),
            bytes.as_mut_ptr().cast(),
            bytes.len(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dead_keys_produce_composed_password_text() {
        let mut compose = make_compose(OsStr::new("en_US.UTF-8")).unwrap();
        let mut bytes = [0; 8];
        assert_eq!(
            composed_text(&mut compose, gdk::Key::dead_acute, &mut bytes),
            Composition::Pending
        );
        assert_eq!(
            composed_text(&mut compose, gdk::Key::e, &mut bytes),
            Composition::Text(2)
        );
        assert_eq!(std::str::from_utf8(&bytes[..2]).unwrap(), "é");
        assert_eq!(
            composed_text(&mut compose, gdk::Key::e, &mut bytes),
            Composition::Plain
        );
    }

    #[test]
    fn truncated_composition_is_rejected_and_reset() {
        let mut compose = make_compose(OsStr::new("en_US.UTF-8")).unwrap();
        let mut bytes = [0; 2];
        assert_eq!(
            composed_text(&mut compose, gdk::Key::dead_acute, &mut bytes),
            Composition::Pending
        );
        assert_eq!(
            composed_text(&mut compose, gdk::Key::e, &mut bytes),
            Composition::TooLong
        );
        assert_eq!(
            composed_text(&mut compose, gdk::Key::e, &mut bytes),
            Composition::Plain
        );
    }
}
