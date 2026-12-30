use std::{
    io::{self, Write},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction, channel, generic::Generic};
use calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
    },
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
        SessionLockSurfaceConfigure,
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, Proxy, QueueHandle, delegate_noop,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_seat, wl_shm, wl_surface},
};

use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};

use crate::{
    auth::{Password, Policy, wipe_text},
    config::Appearance,
    panel::{Panel, Prompt, Status, clock_delay},
    session::{Claim, READY},
    wallpaper::Wallpaper,
};

const MAX_PIXELS: u64 = 24 * 1024 * 1024;
const RETRY_DELAY: Duration = Duration::from_millis(800);

struct Display {
    output: wl_output::WlOutput,
    lock: SessionLockSurface,
    viewport: Option<WpViewport>,
    size: Option<(u32, u32)>,
    scale: i32,
    drawing: bool,
    dirty: bool,
    background: Option<Background>,
}

impl Drop for Display {
    fn drop(&mut self) {
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
    }
}

struct Background {
    size: (u32, u32),
    pixels: Option<Vec<u8>>,
}

struct Locker {
    compositor: CompositorState,
    viewporter: Option<WpViewporter>,
    outputs: OutputState,
    registry: RegistryState,
    seats: SeatState,
    loop_handle: LoopHandle<'static, Locker>,
    shm: Shm,
    pool: SlotPool,
    session_lock: Option<SessionLock>,
    displays: Vec<Display>,
    keyboards: Vec<(wl_seat::WlSeat, wl_keyboard::WlKeyboard)>,
    focus: Option<(wl_keyboard::WlKeyboard, wl_surface::WlSurface)>,
    caps_lock: bool,
    password: Password,
    status: Status,
    retry_at: Instant,
    confirmed: bool,
    finished: bool,
    authenticated: bool,
    auth: Policy,
    auth_results: channel::Sender<bool>,
    panel: Panel,
    wallpaper: Option<Wallpaper>,
}

pub fn run(auth: Policy, claim: Claim) -> Result<()> {
    let connection = claim.connect()?;
    let (globals, queue) = registry_queue_init(&connection).context("read Wayland globals")?;
    let qh = queue.handle();
    let shm = Shm::bind(&globals, &qh).context("bind Wayland shared memory")?;
    let (auth_results, replies) = channel::channel();
    let mut event_loop: EventLoop<Locker> =
        EventLoop::try_new().context("start the locker event loop")?;
    let handle = event_loop.handle();
    let mut appearance = Appearance::load();
    let wallpaper_path = appearance.wallpaper.take();
    let mut locker = Locker {
        compositor: CompositorState::bind(&globals, &qh).context("bind the Wayland compositor")?,
        viewporter: globals.bind(&qh, 1..=1, ()).ok(),
        outputs: OutputState::new(&globals, &qh),
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &qh),
        loop_handle: handle.clone(),
        pool: SlotPool::new(4096, &shm).context("allocate lock surface buffers")?,
        shm,
        session_lock: None,
        displays: Vec::new(),
        keyboards: Vec::new(),
        focus: None,
        caps_lock: false,
        password: Password::default(),
        status: Status::Enter,
        retry_at: Instant::now(),
        confirmed: false,
        finished: false,
        authenticated: false,
        auth,
        auth_results,
        panel: Panel::new(appearance),
        wallpaper: None,
    };
    WaylandSource::new(connection.clone(), queue)
        .insert(handle.clone())
        .map_err(|error| anyhow!("listen for Wayland events. {error}"))?;
    handle
        .insert_source(replies, |event, _, locker| {
            if let channel::Event::Msg(success) = event {
                locker.auth_result(success);
            }
        })
        .map_err(|error| anyhow!("listen for PAM results. {error}"))?;

    locker.session_lock = Some(
        SessionLockState::new(&globals, &qh)
            .lock(&qh)
            .context("request ext-session-lock from the compositor")?,
    );
    for output in locker.outputs.outputs().collect::<Vec<_>>() {
        locker.add_output(output, &qh);
    }

    if let Some(path) = wallpaper_path {
        let (sender, receiver) = channel::channel();
        let listener = handle.insert_source(receiver, |event, _, locker| {
            if let channel::Event::Msg(wallpaper) = event {
                locker.wallpaper = Some(wallpaper);
                locker.redraw();
            }
        });
        match listener {
            Ok(_) => {
                if let Err(error) =
                    thread::Builder::new()
                        .name("visor-wallpaper".into())
                        .spawn(move || match Wallpaper::load(&path) {
                            Ok(wallpaper) => {
                                let _ = sender.send(wallpaper);
                            }
                            Err(error) => eprintln!("visor: load wallpaper. {error:#}"),
                        })
                {
                    eprintln!("visor: start the wallpaper worker. {error}");
                }
            }
            Err(error) => eprintln!("visor: listen for wallpaper. {error}"),
        }
    }

    let mut ready = None;
    let mut ready_attempted = false;
    loop {
        // Process revocation before announcing readiness or handling a successful PAM result.
        if locker.finished {
            bail!("the compositor declined or revoked the Visor lock");
        }
        if locker.authenticated && locker.confirmed {
            if let Some((token, socket)) = ready.take() {
                handle.remove(token);
                drop(socket);
            }
            locker.confirmed = false;
            let lock = locker
                .session_lock
                .take()
                .context("find the active session lock")?;
            lock.unlock();
            connection
                .roundtrip()
                .context("confirm the compositor processed the unlock")?;
            return Ok(());
        }
        if locker.confirmed && !ready_attempted {
            ready_attempted = true;
            // If IPC setup fails, the active lock and its password prompt remain usable.
            // The caller receives a timeout and cannot proceed as though it had confirmation.
            let socket = claim.confirmed();
            if let Ok(socket) = socket {
                let listener = socket
                    .listener
                    .try_clone()
                    .context("clone the Visor confirmation socket");
                match listener.and_then(|listener| {
                    handle
                        .insert_source(
                            Generic::new(listener, Interest::READ, Mode::Level),
                            |_, listener, state| {
                                for _ in 0..32 {
                                    match listener.accept() {
                                        Ok((mut stream, _)) => {
                                            if state.confirmed
                                                && !state.authenticated
                                                && !state.finished
                                            {
                                                let _ = stream.set_nonblocking(true);
                                                let _ = stream.write_all(&[READY]);
                                            }
                                        }
                                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                                            break;
                                        }
                                        Err(error)
                                            if error.kind() == io::ErrorKind::Interrupted =>
                                        {
                                            continue;
                                        }
                                        Err(error) => {
                                            eprintln!(
                                                "visor: stop accepting lock confirmations. {error}"
                                            );
                                            return Ok(PostAction::Disable);
                                        }
                                    }
                                }
                                Ok(PostAction::Continue)
                            },
                        )
                        .map_err(|error| anyhow!("listen for Visor confirmation. {error}"))
                }) {
                    Ok(token) => ready = Some((token, socket)),
                    Err(error) => eprintln!("visor: {error:#}"),
                }
            } else if let Err(error) = socket {
                eprintln!("visor: {error:#}");
            }
        }

        // Set the timeout before sampling local time so a minute boundary between
        // the two operations cannot delay the clock refresh for another minute.
        let delay = clock_delay();
        if locker.panel.refresh_clock() {
            locker.redraw();
        }
        locker.draw(&qh);
        event_loop
            .dispatch(Some(delay), &mut locker)
            .context("dispatch lock events")?;
    }
}

impl Locker {
    fn add_output(&mut self, output: wl_output::WlOutput, qh: &QueueHandle<Self>) {
        let Some(lock) = &self.session_lock else {
            return;
        };
        if self.displays.iter().any(|display| display.output == output) {
            return;
        }
        let surface = self.compositor.create_surface(qh);
        let viewport = self
            .viewporter
            .as_ref()
            .map(|viewporter| viewporter.get_viewport(&surface, qh, ()));
        let lock_surface = lock.create_lock_surface(surface, &output, qh);
        let scale = self
            .outputs
            .info(&output)
            .map_or(1, |info| info.scale_factor.clamp(1, 4));
        self.displays.push(Display {
            output,
            lock: lock_surface,
            viewport,
            size: None,
            scale,
            drawing: false,
            dirty: true,
            background: None,
        });
    }

    fn redraw(&mut self) {
        for display in &mut self.displays {
            display.dirty = true;
        }
    }

    fn draw(&mut self, qh: &QueueHandle<Self>) {
        for display in &mut self.displays {
            if display.drawing || !display.dirty {
                continue;
            }
            let Some((width, height)) = display.size else {
                continue;
            };
            display.dirty = false;
            let on_focus = self
                .focus
                .as_ref()
                .is_some_and(|(_, surface)| *surface == *display.lock.wl_surface());
            let result = draw_display(
                &mut self.pool,
                &mut self.panel,
                display,
                (width, height),
                Prompt {
                    status: self.status,
                    focused: on_focus,
                    count: if on_focus {
                        self.password.len_chars()
                    } else {
                        0
                    },
                    caps_lock: on_focus && self.caps_lock,
                },
                self.wallpaper.as_ref(),
                qh,
            );
            if let Err(error) = result {
                // Keep the compositor lock intact even if an output cannot be drawn.
                eprintln!("visor: draw a lock surface. {error:#}");
            }
        }
    }

    fn attempt_auth(&mut self) {
        if !self.confirmed
            || self.finished
            || self.status == Status::Checking
            || self.password.is_empty()
            || Instant::now() < self.retry_at
            || self.status == Status::TooLong
        {
            return;
        }
        let password = std::mem::take(&mut self.password);
        let auth = self.auth.clone();
        let results = self.auth_results.clone();
        self.status = Status::Checking;
        self.redraw();

        if let Err(error) = thread::Builder::new()
            .name("visor-pam".into())
            .spawn(move || {
                let success = auth.authenticate(password);
                let _ = results.send(success);
            })
        {
            eprintln!("visor: start the PAM worker. {error}");
            self.auth_result(false);
        }
    }

    fn auth_result(&mut self, success: bool) {
        if !self.confirmed || self.finished || self.status != Status::Checking {
            return;
        }
        if success {
            self.authenticated = true;
        } else {
            self.retry_at = Instant::now() + RETRY_DELAY;
            self.status = Status::Denied;
            self.redraw();
        }
    }

    fn clear_focus(&mut self) {
        self.focus = None;
        self.caps_lock = false;
        self.password.clear();
        if self.status != Status::Checking {
            self.status = Status::Enter;
        }
        self.redraw();
    }

    fn key_input(&mut self, keyboard: &wl_keyboard::WlKeyboard, event: KeyEvent, repeated: bool) {
        if self.confirmed
            && !self.finished
            && !self.authenticated
            && self.status != Status::Checking
            && self
                .focus
                .as_ref()
                .is_some_and(|(focused, _)| focused == keyboard)
        {
            match event.keysym {
                Keysym::Return | Keysym::KP_Enter => {
                    if !repeated {
                        self.attempt_auth();
                    }
                }
                Keysym::Escape => {
                    self.password.clear();
                    self.status = Status::Enter;
                }
                Keysym::BackSpace => {
                    self.password.pop();
                    self.status = Status::Enter;
                }
                _ => {
                    if self.status != Status::TooLong
                        && let Some(text) = event.utf8.as_deref()
                        && !text.is_empty()
                        && !text.chars().any(char::is_control)
                    {
                        self.status = if self.password.push(text) {
                            Status::Enter
                        } else {
                            self.password.clear();
                            Status::TooLong
                        };
                    }
                }
            }
            self.redraw();
        }
        if let Some(text) = event.utf8 {
            wipe_text(text);
        }
    }

    fn drop_keyboard(&mut self, seat: &wl_seat::WlSeat) {
        if let Some(index) = self.keyboards.iter().position(|(known, _)| known == seat) {
            let (_, keyboard) = self.keyboards.swap_remove(index);
            if self
                .focus
                .as_ref()
                .is_some_and(|(focused, _)| *focused == keyboard)
            {
                self.clear_focus();
            }
            if keyboard.version() >= 3 {
                keyboard.release();
            }
        }
    }
}

struct FrameSize {
    pixels: (u32, u32),
    scale: i32,
    downsampled: bool,
}

impl FrameSize {
    fn new((width, height): (u32, u32), scale: i32, has_viewport: bool) -> Result<Self> {
        let area = u64::from(width) * u64::from(height);
        ensure!(
            width > 0 && height > 0 && width <= i32::MAX as u32 && height <= i32::MAX as u32,
            "unsupported lock surface dimensions"
        );
        if area <= MAX_PIXELS {
            let scale = if area * (scale as u64).pow(2) <= MAX_PIXELS {
                scale
            } else {
                1
            };
            return Ok(Self {
                pixels: (width * scale as u32, height * scale as u32),
                scale,
                downsampled: false,
            });
        }

        ensure!(has_viewport, "large lock surfaces require wp_viewporter");
        let mut divisor = 2;
        loop {
            let pixels = (width.div_ceil(divisor), height.div_ceil(divisor));
            if u64::from(pixels.0) * u64::from(pixels.1) <= MAX_PIXELS {
                return Ok(Self {
                    pixels,
                    scale: 1,
                    downsampled: true,
                });
            }
            divisor *= 2;
        }
    }
}

fn draw_display(
    pool: &mut SlotPool,
    panel: &mut Panel,
    display: &mut Display,
    (width, height): (u32, u32),
    prompt: Prompt,
    wallpaper: Option<&Wallpaper>,
    qh: &QueueHandle<Locker>,
) -> Result<()> {
    let frame = FrameSize::new((width, height), display.scale, display.viewport.is_some())?;
    let (pixel_width, pixel_height) = frame.pixels;
    let (buffer, canvas) = pool
        .create_buffer(
            pixel_width as i32,
            pixel_height as i32,
            (pixel_width * 4) as i32,
            wl_shm::Format::Xrgb8888,
        )
        .context("allocate a Visor surface buffer")?;
    // The shared-memory slot can include alignment padding beyond the frame.
    let canvas = &mut canvas[..pixel_width as usize * pixel_height as usize * 4];
    let size = (pixel_width, pixel_height);
    let color = panel.background();
    if let Some(wallpaper) = wallpaper
        && display
            .background
            .as_ref()
            .is_none_or(|background| background.size != size)
    {
        display.background = None;
        let pixels = wallpaper
            .render(pixel_width, pixel_height, color)
            .map_err(|error| eprintln!("visor: render wallpaper. {error:#}"))
            .ok();
        display.background = Some(Background { size, pixels });
    }
    if let Some(pixels) = display
        .background
        .as_ref()
        .and_then(|background| background.pixels.as_ref())
    {
        canvas.copy_from_slice(pixels);
    } else {
        let [r, g, b, _] = color;
        let pixel = u32::from_be_bytes([0, r, g, b]).to_ne_bytes();
        canvas.as_chunks_mut::<4>().0.fill(pixel);
    }
    panel.draw(canvas, size, frame.scale as u32, prompt);
    let surface = display.lock.wl_surface();
    surface.set_buffer_scale(frame.scale);
    if let Some(viewport) = &display.viewport {
        let (width, height) = if frame.downsampled {
            (width as i32, height as i32)
        } else {
            (-1, -1)
        };
        viewport.set_destination(width, height);
    }
    buffer
        .attach_to(surface)
        .context("attach the Visor lock surface")?;
    surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
    surface.frame(qh, FrameCallbackData(surface.clone()));
    surface.commit();
    display.drawing = true;
    Ok(())
}

impl SessionLockHandler for Locker {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.confirmed = true;
    }
    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.finished = true;
        self.confirmed = false;
        self.password.clear();
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        lock: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        if let Some(display) = self
            .displays
            .iter_mut()
            .find(|display| display.lock.wl_surface() == lock.wl_surface())
        {
            display.size = Some(configure.new_size);
            display.drawing = false;
            display.dirty = true;
        }
    }
}

impl OutputHandler for Locker {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if !self.finished {
            self.add_output(output, qh);
        }
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let lost_focus = self.displays.iter().any(|display| {
            display.output == output
                && self
                    .focus
                    .as_ref()
                    .is_some_and(|(_, surface)| *surface == *display.lock.wl_surface())
        });
        self.displays.retain(|display| display.output != output);
        if lost_focus {
            self.clear_focus();
        }
    }
}

impl CompositorHandler for Locker {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        scale: i32,
    ) {
        if let Some(display) = self
            .displays
            .iter_mut()
            .find(|display| display.lock.wl_surface() == surface)
        {
            display.scale = scale.clamp(1, 4);
            display.dirty = true;
        }
    }
    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if let Some(display) = self
            .displays
            .iter_mut()
            .find(|display| display.lock.wl_surface() == surface)
        {
            display.drawing = false;
        }
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl SeatHandler for Locker {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Keyboard && !self.keyboards.iter().any(|(known, _)| *known == seat) {
            match self.seats.get_keyboard_with_repeat(
                qh,
                &seat,
                None,
                self.loop_handle.clone(),
                Box::new(|locker, keyboard, event| locker.key_input(keyboard, event, true)),
            ) {
                Ok(keyboard) => self.keyboards.push((seat, keyboard)),
                Err(error) => eprintln!("visor: connect a lock keyboard. {error}"),
            }
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Keyboard {
            self.drop_keyboard(&seat);
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.drop_keyboard(&seat);
    }
}

impl KeyboardHandler for Locker {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        if self
            .displays
            .iter()
            .any(|display| display.lock.wl_surface() == surface)
        {
            if self
                .focus
                .as_ref()
                .is_some_and(|(focused, _)| focused != keyboard)
            {
                self.clear_focus();
            }
            self.focus = Some((keyboard.clone(), surface.clone()));
            self.redraw();
        }
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self
            .focus
            .as_ref()
            .is_some_and(|(focused, target)| focused == keyboard && target == surface)
        {
            self.clear_focus();
        }
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key_input(keyboard, event, false);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key_input(keyboard, event, true);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if let Some(text) = event.utf8 {
            wipe_text(text);
        }
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        if self
            .focus
            .as_ref()
            .is_some_and(|(focused, _)| focused == keyboard)
        {
            self.caps_lock = modifiers.caps_lock;
            self.redraw();
        }
    }
}

impl ProvidesRegistryState for Locker {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl ShmHandler for Locker {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_dispatch2!(Locker);
delegate_registry!(Locker);

delegate_noop!(Locker: ignore WpViewporter);
delegate_noop!(Locker: ignore WpViewport);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_8k_uses_a_bounded_viewport_buffer() {
        let native = FrameSize::new((7680, 4320), 1, true).unwrap();
        assert!(native.downsampled);
        assert_eq!(native.pixels, (3840, 2160));
        assert_eq!(native.scale, 1);
        let scaled = FrameSize::new((3840, 2160), 2, true).unwrap();
        assert!(!scaled.downsampled);
        assert_eq!(scaled.pixels, (3840, 2160));
        assert_eq!(scaled.scale, 1);
    }
}
