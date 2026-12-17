//! WinCraft for Horizon: windows of this computer (MATLAB, a browser, Discord...) live on screens
//! hanging in the world, and driven from the game.
//!
//! - `/wincraft place 1 4 MATLAB` hangs screen 1, 4 blocks wide, on the block face under the
//!   crosshair, showing the window whose title contains "MATLAB".
//! - Aim at a screen: left and right click, the wheel and hovering go to the window under the
//!   crosshair, where they land on the picture.
//! - Middle click on a screen takes control of it: the mouse moves a pointer over the window
//!   (the player stays still), its buttons and wheel click there, and the keyboard types into
//!   it. Escape gives the mouse and keyboard back to the game.
//!
//! The input goes to the window as messages, so the game keeps the focus (Windows only).
//! Each of the four slots is a render pipeline of its own whose buffer holds the slot's latest
//! picture and pointer; `screen.wgsl` draws them.

mod capture;
mod input;
mod screens;

use capture::{Area, BUFFER_BYTES, Feed, Source};
use input::Button;
use mod_api::{
    ClientHost, ClientResourcesReloadedEvent, ClientSetupEvent, ClientTickPostEvent, Command,
    CommandEvent, ConfigFileError, ConfigPath, CrosshairTarget, Flow, Hooks, Identifier,
    KeyMappingPreEvent, MouseScrollingEvent, PipelineBlend, PipelineQuad,
    RegisterClientCommandsEvent, RegisterRenderPipelinesEvent, RegistrationContext,
    RenderPipeline, RenderPipelineRef, ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent,
    ScreenKeyReleasedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenMouseButtonReleasedPreEvent, ScreenMouseScrolledPreEvent,
    ScreenTransparentBackgroundEvent, SubmitCustomGeometryEvent, Text, WorldDepth,
};
use screens::{SLOTS, Screen};
use std::sync::Mutex;
use std::sync::atomic::Ordering;

/// This mod's id, as its own screen is opened with.
const MOD_ID: &str = "wincraft";
/// How far away a screen still takes clicks, in blocks.
const REACH: f64 = 32.0;
/// GLFW's Control modifier bit.
const CONTROL: u32 = 2;

#[derive(Default)]
struct Slot {
    screen: Option<Screen>,
    feed: Option<Feed>,
    pipeline: Option<RenderPipelineRef>,
    /// The feed generation last written into the buffer.
    uploaded: u64,
    /// The shape (height / width) of the picture in the buffer.
    aspect: Option<f64>,
    /// Where the picture in the buffer was taken from on the desktop.
    area: Option<Area>,
    /// The size of the picture in the buffer; (0, 0) for none.
    size: (u32, u32),
}

/// Control of one screen: the mouse moves a pointer over it and the keyboard types into it.
struct Control {
    slot: usize,
    pointer: [f64; 2],
    /// `mod_screen_mouse_motion` when the pointer was last moved.
    motion: Option<[f64; 2]>,
}

/// A spot of a screen: its slot and the picture point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    slot: usize,
    uv: [f64; 2],
}

struct State {
    slots: [Slot; SLOTS],
    /// The save file of the world in play; `None` outside a world.
    file: Option<ConfigPath>,
    /// The screen spot under the crosshair, as last seen.
    aim: Option<Spot>,
    /// The window buttons held down by the player, and the screen they went to.
    held: [bool; 3],
    held_slot: Option<usize>,
    control: Option<Control>,
    /// The window that gets typed keys: the last one clicked.
    keyboard: Option<u32>,
    /// Desktop pixels the pointer moves per unit of mouse motion.
    sensitivity: f64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            slots: Default::default(),
            file: None,
            aim: None,
            held: [false; 3],
            held_slot: None,
            control: None,
            keyboard: None,
            sensitivity: 1.0,
        }
    }
}

#[derive(Default)]
struct WinCraft(Mutex<State>);

fn pipeline_id(slot: usize) -> Identifier {
    Identifier::parse(&format!("wincraft:screen_{slot}")).expect("a valid id")
}

/// `ConfigPath` refuses `:`, `/` and `\`, which a save folder or address can hold.
fn escape(part: &str) -> String {
    part.replace('%', "%25")
        .replace('/', "%2F")
        .replace(':', "%3A")
        .replace('\\', "%5C")
}

/// The save file of the world in play: one per single-player save, one per server address.
fn world_file(host: &dyn ClientHost) -> Option<ConfigPath> {
    let server = host.client_session().client_server()?;
    let key = match (server.save_folder, server.address) {
        (Some(save), _) => format!("saves/{}", escape(&save)),
        (None, Some(address)) => format!("servers/{}", escape(&address)),
        (None, None) => return None,
    };
    ConfigPath::new(&format!("{key}.txt")).ok()
}

fn say(host: &mut dyn ClientHost, line: impl Into<String>) {
    let _ = host.chat_line(Text::literal(format!("[WinCraft] {}", line.into())));
}

const HELP: &[&str] = &[
    "/wincraft windows : les fenêtres ouvertes que tu peux afficher",
    "/wincraft place <1-4> <largeur> <titre|monitor N> : écran sur la face visée",
    "/wincraft source <1-4> <titre|monitor N>  ·  /wincraft size <1-4> <largeur>",
    "/wincraft remove <1-4>  ·  /wincraft list  ·  /wincraft fps <1-60>  ·  /wincraft sensitivity <x>",
    "Vise un écran : clic gauche/droit et molette vont à la fenêtre.",
    "Clic molette sur un écran : prendre le contrôle (souris + clavier). Échap pour rendre la main.",
];

impl State {
    fn set_screen(&mut self, slot: usize, screen: Option<Screen>) {
        let entry = &mut self.slots[slot];
        let same_source = match (&entry.feed, &screen) {
            (Some(feed), Some(screen)) => feed.source() == &screen.source,
            _ => false,
        };
        if !same_source {
            entry.feed = screen.as_ref().map(|s| Feed::start(s.source.clone()));
            entry.uploaded = 0;
            entry.aspect = None;
            entry.area = None;
            entry.size = (0, 0);
        }
        entry.screen = screen;
        if screen_gone(entry) && self.control.as_ref().is_some_and(|c| c.slot == slot) {
            self.control = None;
        }
    }

    fn save(&self, host: &dyn ClientHost) {
        let Some(file) = &self.file else { return };
        let screens: [Option<Screen>; SLOTS] =
            std::array::from_fn(|i| self.slots[i].screen.clone());
        if let Err(error) = host
            .data_files()
            .write(file, screens::save(&screens).as_bytes())
        {
            eprintln!("wincraft: could not save the screens: {error}");
        }
    }

    /// Follow the world in play: load its screens when it changes, stop every feed on leaving.
    fn follow_world(&mut self, host: &dyn ClientHost) {
        let file = world_file(host);
        if file == self.file {
            return;
        }
        let loaded = match &file {
            Some(path) => match host.data_files().read(path) {
                Ok(bytes) => screens::load(&String::from_utf8_lossy(&bytes)),
                Err(ConfigFileError::NotFound) => Default::default(),
                Err(error) => {
                    eprintln!("wincraft: could not read the screens: {error}");
                    Default::default()
                }
            },
            None => Default::default(),
        };
        self.file = file;
        for (slot, screen) in loaded.into_iter().enumerate() {
            self.set_screen(slot, screen);
        }
        self.aim = None;
        self.control = None;
    }

    fn resolve_pipelines(&mut self, host: &dyn ClientHost) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            slot.pipeline = host.render_assets().render_pipeline(&pipeline_id(i)).ok();
            if slot.pipeline.is_none() {
                eprintln!("wincraft: pipeline {} is not available", pipeline_id(i));
            }
            slot.uploaded = 0;
        }
    }

    /// The screen spot under the crosshair: the nearest screen of this dimension the sight line
    /// meets within reach, unless the block under the crosshair is nearer.
    fn find_aim(&self, host: &dyn ClientHost) -> Option<Spot> {
        let camera = host.camera()?;
        let eye = camera.position;
        let dir = screens::sight(camera.yaw, camera.pitch);
        let dimension = host.dimension();
        let (distance, spot) = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(slot, entry)| {
                let screen = entry.screen.as_ref()?;
                if screen.dimension != dimension {
                    return None;
                }
                let (distance, uv) = screen.hit(eye, dir, entry.aspect?, REACH)?;
                Some((distance, Spot { slot, uv }))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        if let Some(CrosshairTarget::Block { hit, .. }) = host.crosshair_target() {
            let block = (0..3).map(|i| (hit.point[i] - eye[i]).powi(2)).sum::<f64>().sqrt();
            if block + 0.02 < distance {
                return None;
            }
        }
        Some(spot)
    }

    fn area(&self, slot: usize) -> Option<Area> {
        self.slots[slot].area
    }

    /// Lets go of every window button the player holds.
    fn release_all(&mut self) {
        if let Some(slot) = self.held_slot.take() {
            let uv = match (&self.control, self.aim) {
                (Some(control), _) if control.slot == slot => control.pointer,
                (_, Some(aim)) if aim.slot == slot => aim.uv,
                _ => [0.5, 0.5],
            };
            if let Some(area) = self.area(slot) {
                for button in Button::ALL {
                    if self.held[button.index()] {
                        self.held[button.index()] = false;
                        input::mouse_button(&area, uv, button, false, self.held);
                    }
                }
            }
        }
        self.held = [false; 3];
    }

    /// A window button pressed or let go at `spot`.
    fn button(&mut self, spot: Spot, button: Button, down: bool) {
        let Some(area) = self.area(spot.slot) else { return };
        if down {
            if self.held_slot.is_some_and(|slot| slot != spot.slot) {
                self.release_all();
            }
            self.held[button.index()] = true;
            self.held_slot = Some(spot.slot);
        } else {
            self.held[button.index()] = false;
            if self.held == [false; 3] {
                self.held_slot = None;
            }
        }
        if let Some(window) = input::mouse_button(&area, spot.uv, button, down, self.held) {
            if down {
                self.keyboard = Some(window);
            }
        }
    }

    /// The window typed keys go to: the last one clicked, else the one under the pointer.
    fn keyboard_window(&mut self) -> Option<u32> {
        if self.keyboard.is_none() {
            let control = self.control.as_ref()?;
            let area = self.area(control.slot)?;
            self.keyboard = input::mouse_move(&area, control.pointer, self.held);
        }
        self.keyboard
    }

    /// Moves the controlled pointer by the mouse motion since last time.
    fn follow_motion(&mut self, motion: Option<[f64; 2]>) {
        let sensitivity = self.sensitivity;
        let Some(control) = &mut self.control else { return };
        let Some(area) = self.slots[control.slot].area else { return };
        let Some(motion) = motion else { return };
        let last = control.motion.replace(motion).unwrap_or(motion);
        let [dx, dy] = [motion[0] - last[0], motion[1] - last[1]];
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        let w = f64::from(area.width.max(1));
        let h = f64::from(area.height.max(1));
        control.pointer = [
            (control.pointer[0] + dx * sensitivity / w).clamp(0.0, 1.0),
            (control.pointer[1] + dy * sensitivity / h).clamp(0.0, 1.0),
        ];
        input::mouse_move(&area, control.pointer, self.held);
    }

    /// The pointer drawn on `slot`'s picture, if any.
    fn pointer(&self, slot: usize) -> Option<[f64; 2]> {
        match (&self.control, self.aim) {
            (Some(control), _) => (control.slot == slot).then_some(control.pointer),
            (None, Some(aim)) if aim.slot == slot => Some(aim.uv),
            _ => None,
        }
    }
}

fn screen_gone(slot: &Slot) -> bool {
    slot.screen.is_none()
}

/// Parse a slot number typed by the player (1 to 4) into an index.
fn slot_index(word: Option<&str>) -> Result<usize, String> {
    let word = word.ok_or("il manque le numéro d'écran (1 à 4)")?;
    match word.parse::<usize>() {
        Ok(n @ 1..=SLOTS) => Ok(n - 1),
        _ => Err(format!("« {word} » : le numéro d'écran va de 1 à {SLOTS}")),
    }
}

fn width(word: Option<&str>) -> Result<f64, String> {
    let word = word.ok_or("il manque la largeur, en blocs")?;
    match word.replace(',', ".").parse::<f64>() {
        Ok(w) if w.is_finite() && (0.25..=64.0).contains(&w) => Ok(w),
        _ => Err(format!("« {word} » : la largeur va de 0.25 à 64 blocs")),
    }
}

/// The rest of the line after `skip` words, as a source.
fn rest_source(line: &str, skip: usize) -> Result<Source, String> {
    let rest = line.split_whitespace().skip(skip).collect::<Vec<_>>().join(" ");
    Source::parse(&rest).ok_or_else(|| {
        "il manque la source : un morceau du titre de la fenêtre, ou « monitor 1 »".to_owned()
    })
}

impl WinCraft {
    fn run(&self, host: &mut dyn ClientHost, line: &str) -> Result<(), String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let mut state = self.0.lock().unwrap();
        state.follow_world(host);
        match words.get(1).copied().unwrap_or("help") {
            "windows" => {
                let titles = capture::window_titles();
                if titles.is_empty() {
                    say(host, "aucune fenêtre visible trouvée");
                }
                for title in titles.iter().take(15) {
                    say(host, format!("• {title}"));
                }
                say(host, format!("écrans : monitor 1 à monitor {}", capture::monitor_count()));
            }
            "place" => {
                let slot = slot_index(words.get(2).copied())?;
                let width = width(words.get(3).copied())?;
                let source = rest_source(line, 4)?;
                let Some(CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target() else {
                    return Err("vise la face d'un bloc pour y accrocher l'écran".into());
                };
                let yaw = host.camera().map_or(0.0, |camera| camera.yaw);
                let screen = Screen::on_face(
                    host.dimension(),
                    [pos.x, pos.y, pos.z],
                    hit.face,
                    yaw,
                    width,
                    source.clone(),
                );
                state.set_screen(slot, Some(screen));
                state.save(host);
                say(host, format!("écran {} : {}", slot + 1, source.text()));
            }
            "source" => {
                let slot = slot_index(words.get(2).copied())?;
                let source = rest_source(line, 3)?;
                let mut screen = state.slots[slot]
                    .screen
                    .clone()
                    .ok_or(format!("l'écran {} n'est pas placé", slot + 1))?;
                screen.source = source.clone();
                state.set_screen(slot, Some(screen));
                state.save(host);
                say(host, format!("écran {} : {}", slot + 1, source.text()));
            }
            "size" => {
                let slot = slot_index(words.get(2).copied())?;
                let width = width(words.get(3).copied())?;
                let mut screen = state.slots[slot]
                    .screen
                    .clone()
                    .ok_or(format!("l'écran {} n'est pas placé", slot + 1))?;
                screen.width = width;
                state.set_screen(slot, Some(screen));
                state.save(host);
            }
            "remove" => {
                let slot = slot_index(words.get(2).copied())?;
                state.set_screen(slot, None);
                state.save(host);
                say(host, format!("écran {} retiré", slot + 1));
            }
            "list" => {
                for (i, slot) in state.slots.iter().enumerate() {
                    let text = match &slot.screen {
                        Some(s) => {
                            let [x, y, z] = s.center.map(|v| v.floor() as i64);
                            let live = if slot.aspect.is_some() { "en direct" } else { "pas de signal" };
                            format!("{} — {} blocs à {x} {y} {z} ({live})", s.source.text(), s.width)
                        }
                        None => "libre".to_owned(),
                    };
                    say(host, format!("{} : {text}", i + 1));
                }
            }
            "fps" => {
                let fps = words
                    .get(2)
                    .and_then(|w| w.parse::<u32>().ok())
                    .filter(|f| (1..=60).contains(f))
                    .ok_or("donne un nombre d'images par seconde, de 1 à 60")?;
                capture::FPS.store(fps, Ordering::Relaxed);
                say(host, format!("{fps} images par seconde"));
            }
            "sensitivity" => {
                let value = words
                    .get(2)
                    .and_then(|w| w.replace(',', ".").parse::<f64>().ok())
                    .filter(|v| v.is_finite() && (0.05..=20.0).contains(v))
                    .ok_or("donne une sensibilité de 0.05 à 20 (1 par défaut)")?;
                state.sensitivity = value;
                say(host, format!("sensibilité du pointeur : {value}"));
            }
            _ => {
                for line in HELP {
                    say(host, *line);
                }
            }
        }
        Ok(())
    }

    /// True when this mod's own screen (control mode) is the open screen.
    fn controlling(host: &dyn ClientHost, screen_id: &str) -> bool {
        screen_id == "mod" && host.mod_screen() == Some(MOD_ID)
    }
}

#[mod_api::horizon_mod]
impl Hooks for WinCraft {
    fn register_render_pipelines(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterRenderPipelinesEvent<'_>,
    ) {
        let shader = Identifier::parse("wincraft:screen").expect("a valid id");
        for slot in 0..SLOTS {
            event.pipelines.push(
                RenderPipeline::new(
                    pipeline_id(slot),
                    shader.clone(),
                    PipelineBlend::Translucent,
                    WorldDepth::Tested,
                )
                .reads_buffer("pixels", BUFFER_BYTES)
                .optional(),
            );
        }
    }

    fn client_setup(&self, host: &mut dyn ClientHost, _: &mut ClientSetupEvent) {
        self.0.lock().unwrap().resolve_pipelines(host);
    }

    fn client_resources_reloaded(
        &self,
        host: &mut dyn ClientHost,
        _: &mut ClientResourcesReloadedEvent,
    ) {
        self.0.lock().unwrap().resolve_pipelines(host);
    }

    fn register_client_commands(
        &self,
        _: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        event.commands.push(Command::new("wincraft"));
        event.commands.push(Command::new("wincraft <args:text>"));
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let line = event.command.trim();
        if line != "wincraft" && !line.starts_with("wincraft ") {
            return Flow::Continue;
        }
        if let Err(error) = self.run(host, line) {
            say(host, error);
        }
        Flow::Cancel
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let mut state = self.0.lock().unwrap();
        state.follow_world(host);
        if state.control.is_some() {
            if host.mod_screen() == Some(MOD_ID) {
                // Keep the pointer grabbed (a focus loss frees it).
                host.mod_screen_grab_pointer(MOD_ID, true);
            } else {
                // The control screen closed (Escape): hand everything back.
                state.release_all();
                state.control = None;
                state.keyboard = None;
            }
            return;
        }
        // Hover: the window sees the pointer move under the crosshair.
        let aim = state.find_aim(host);
        if aim != state.aim {
            if let Some(spot) = aim {
                if let Some(area) = state.area(spot.slot) {
                    input::mouse_move(&area, spot.uv, state.held);
                }
            }
            state.aim = aim;
        }
    }

    fn key_mapping_pre(&self, host: &mut dyn ClientHost, event: &mut KeyMappingPreEvent<'_>) -> Flow {
        let button = match event.mapping {
            "key.attack" => Button::Left,
            "key.use" => Button::Right,
            "key.pickItem" => Button::Middle,
            _ => return Flow::Continue,
        };
        let mut state = self.0.lock().unwrap();
        if !event.pressed {
            // A release can't be canceled; let go of the window's button if it went there.
            if state.held[button.index()] {
                let slot = state.held_slot;
                let uv = state.aim.filter(|aim| Some(aim.slot) == slot).map(|aim| aim.uv);
                if let (Some(slot), Some(uv)) = (slot, uv) {
                    state.button(Spot { slot, uv }, button, false);
                } else {
                    state.held[button.index()] = false;
                    state.release_all();
                }
            }
            return Flow::Continue;
        }
        let Some(spot) = state.find_aim(host) else {
            return Flow::Continue;
        };
        state.aim = Some(spot);
        if button == Button::Middle {
            // Take control of this screen.
            if host.mod_screen_open(MOD_ID) {
                state.release_all();
                state.control = Some(Control {
                    slot: spot.slot,
                    pointer: spot.uv,
                    motion: None,
                });
                state.keyboard = None;
                host.mod_screen_grab_pointer(MOD_ID, true);
                drop(state);
                say(host, "contrôle de l'écran : souris et clavier vont à la fenêtre. Échap pour rendre la main.");
            }
            return Flow::Cancel;
        }
        state.button(spot, button, true);
        Flow::Cancel
    }

    fn mouse_scrolling(&self, host: &mut dyn ClientHost, event: &mut MouseScrollingEvent) -> Flow {
        let state = self.0.lock().unwrap();
        let Some(spot) = state.find_aim(host) else {
            return Flow::Continue;
        };
        if let Some(area) = state.area(spot.slot) {
            input::wheel(&area, spot.uv, event.scroll, state.held);
        }
        Flow::Cancel
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if !Self::controlling(host, event.screen.id) {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        if let (Some(control), Some(button)) = (&state.control, Button::from_glfw(event.button)) {
            let spot = Spot { slot: control.slot, uv: control.pointer };
            state.button(spot, button, true);
        }
        Flow::Cancel
    }

    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> Flow {
        if !Self::controlling(host, event.screen.id) {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        if let (Some(control), Some(button)) = (&state.control, Button::from_glfw(event.button)) {
            let spot = Spot { slot: control.slot, uv: control.pointer };
            if state.held[button.index()] {
                state.button(spot, button, false);
            }
        }
        Flow::Cancel
    }

    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        if !Self::controlling(host, event.screen.id) {
            return Flow::Continue;
        }
        let state = self.0.lock().unwrap();
        if let Some(control) = &state.control {
            if let Some(area) = state.area(control.slot) {
                input::wheel(&area, control.pointer, event.scroll, state.held);
            }
        }
        Flow::Cancel
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        // Escape closes the control screen as any screen: the game takes it.
        if !Self::controlling(host, event.screen.id) || event.key == "key.keyboard.escape" {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        let Some(window) = state.keyboard_window() else {
            return Flow::Cancel;
        };
        if let Some(vk) = input::virtual_key(event.key) {
            input::key(window, vk, true);
        } else if event.modifiers & CONTROL != 0 {
            if let Some(c) = input::control_char(event.key) {
                input::typed(window, c);
            }
        }
        Flow::Cancel
    }

    fn screen_key_released_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyReleasedPreEvent<'_>,
    ) -> Flow {
        if !Self::controlling(host, event.screen.id) {
            return Flow::Continue;
        }
        let state = self.0.lock().unwrap();
        if let (Some(window), Some(vk)) = (state.keyboard, input::virtual_key(event.key)) {
            input::key(window, vk, false);
        }
        Flow::Cancel
    }

    fn screen_char_typed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenCharTypedPreEvent<'_>,
    ) -> Flow {
        if !Self::controlling(host, event.screen.id) {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        if let Some(window) = state.keyboard_window() {
            input::typed(window, event.c);
        }
        Flow::Cancel
    }

    fn screen_transparent_background(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenTransparentBackgroundEvent<'_>,
    ) -> Flow {
        // No dark veil over the world while controlling a screen: the screen must stay readable.
        if event.screen == "mod" && host.mod_screen() == Some(MOD_ID) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        let dimension = host.dimension();
        let mut state = self.0.lock().unwrap();
        // The controlled pointer follows the mouse every frame, not every tick.
        if state.control.is_some() {
            state.follow_motion(host.mod_screen_mouse_motion(MOD_ID));
        }
        let pointers: [Option<[f64; 2]>; SLOTS] = std::array::from_fn(|i| state.pointer(i));
        for (index, slot) in state.slots.iter_mut().enumerate() {
            let (Some(screen), Some(pipeline)) = (&slot.screen, slot.pipeline) else {
                continue;
            };
            if screen.dimension != dimension {
                continue;
            }
            if let Some(feed) = &slot.feed {
                let (generation, frame) = feed.latest();
                if generation != slot.uploaded {
                    let pixels = match &frame {
                        Some(f) => event.draw.write_pipeline_buffer(pipeline, 0, 16, &f.rgba),
                        None => Ok(()),
                    };
                    match pixels {
                        Ok(()) => {
                            slot.uploaded = generation;
                            slot.aspect = frame.as_ref().map(|f| f64::from(f.height) / f64::from(f.width));
                            slot.area = frame.as_ref().map(|f| f.area);
                            slot.size = frame.as_ref().map_or((0, 0), |f| (f.width, f.height));
                        }
                        Err(error) => eprintln!("wincraft: picture not uploaded: {error:?}"),
                    }
                }
            }
            // The header every frame: the picture's size (0 for no signal) and the pointer.
            let (w, h) = slot.size;
            let pointer = pointers[index].map_or([-1.0f32, -1.0], |p| [p[0] as f32, p[1] as f32]);
            let mut header = [0u8; 16];
            header[0..4].copy_from_slice(&w.to_le_bytes());
            header[4..8].copy_from_slice(&h.to_le_bytes());
            header[8..12].copy_from_slice(&pointer[0].to_le_bytes());
            header[12..16].copy_from_slice(&pointer[1].to_le_bytes());
            if let Err(error) = event.draw.write_pipeline_buffer(pipeline, 0, 0, &header) {
                eprintln!("wincraft: header not written: {error:?}");
            }
            let corners = screen.corners(slot.aspect.unwrap_or(9.0 / 16.0));
            if let Err(error) = event
                .draw
                .pipeline_quads(pipeline, &[PipelineQuad::spanning(corners, 0xFFFF_FFFF)])
            {
                eprintln!("wincraft: screen not drawn: {error:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_read_their_numbers_and_sources() {
        assert_eq!(slot_index(Some("1")), Ok(0));
        assert_eq!(slot_index(Some("4")), Ok(3));
        assert!(slot_index(Some("5")).is_err());
        assert!(slot_index(None).is_err());
        assert_eq!(width(Some("3,5")), Ok(3.5));
        assert!(width(Some("0")).is_err());
        assert_eq!(
            rest_source("wincraft place 1 4 Figure 1 - MATLAB", 4),
            Ok(Source::Window("Figure 1 - MATLAB".into()))
        );
        assert_eq!(rest_source("wincraft source 2 monitor 2", 3), Ok(Source::Monitor(2)));
        assert!(rest_source("wincraft place 1 4", 4).is_err());
    }

    #[test]
    fn the_controlled_pointer_follows_the_mouse_and_stays_on_the_picture() {
        let mut state = State::default();
        state.slots[0].area = Some(Area { window: None, x: 0, y: 0, width: 1000, height: 500 });
        state.control = Some(Control { slot: 0, pointer: [0.5, 0.5], motion: None });
        // The first reading only sets where the motion starts.
        state.follow_motion(Some([300.0, 40.0]));
        assert_eq!(state.control.as_ref().unwrap().pointer, [0.5, 0.5]);
        // 100 units right and 50 down at sensitivity 1: 100 / 1000 and 50 / 500 of the picture.
        state.follow_motion(Some([400.0, 90.0]));
        let p = state.control.as_ref().unwrap().pointer;
        assert!((p[0] - 0.6).abs() < 1e-9 && (p[1] - 0.6).abs() < 1e-9);
        // Far past the edge: held on it.
        state.follow_motion(Some([5000.0, -9000.0]));
        assert_eq!(state.control.as_ref().unwrap().pointer, [1.0, 0.0]);
        assert_eq!(state.pointer(0), Some([1.0, 0.0]));
        assert_eq!(state.pointer(1), None);
    }

    #[test]
    fn buttons_are_let_go_when_control_changes_hands() {
        let mut state = State::default();
        let area = Area { window: None, x: 0, y: 0, width: 10, height: 10 };
        state.slots[0].area = Some(area);
        state.slots[1].area = Some(area);
        state.button(Spot { slot: 0, uv: [0.1, 0.1] }, Button::Left, true);
        assert_eq!((state.held, state.held_slot), ([true, false, false], Some(0)));
        // A press on another screen lets go of the first one's button.
        state.button(Spot { slot: 1, uv: [0.1, 0.1] }, Button::Right, true);
        assert_eq!((state.held, state.held_slot), ([false, true, false], Some(1)));
        state.button(Spot { slot: 1, uv: [0.1, 0.1] }, Button::Right, false);
        assert_eq!((state.held, state.held_slot), ([false; 3], None));
    }
}
