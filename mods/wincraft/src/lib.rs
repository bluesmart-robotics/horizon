//! WinCraft for Horizon: windows of this computer (MATLAB, a browser, Discord...) live on screen
//! blocks in the world, and are driven from the game.
//!
//! - Place `wincraft:ecran` blocks: blocks side by side that face the same way make one screen.
//!   Breaking a block shrinks the screen, or takes it away.
//! - Right click a screen that shows nothing (or Shift + right click any screen) opens a menu of
//!   the visible windows and monitors to show on it.
//! - Aim at a screen: left and right click, the wheel and hovering go to the window under the
//!   crosshair, where they land on the picture. Hold Shift to use the block as a block (break it,
//!   place against it).
//! - Middle click on a screen takes control of it: the mouse moves a pointer over the window
//!   (the player stays still), its buttons and wheel click there, and the keyboard types into
//!   it. Escape gives the mouse and keyboard back to the game.
//!
//! The input goes to the window as messages, so the game keeps the focus (Windows only).
//! The four nearest screens that show something each get a slot: a render pipeline of its own
//! whose buffer holds the slot's latest picture and pointer; `screen.wgsl` draws them.

mod block;
mod capture;
mod input;
mod menu;
mod screens;
mod walls;

use block::{BLOCK_ID, with_seen};
use capture::{Area, BUFFER_BYTES, Feed, Source};
use input::Button;
use menu::{Choice, Menu};
use mod_api::{
    ClientBlockChangedEvent, ClientHost, ClientResourcesReloadedEvent, ClientSetupEvent,
    ClientTickPostEvent, Command, CommandEvent, ConfigFileError, ConfigPath, CrosshairTarget,
    Flow, Hooks, Identifier, KeyMappingPreEvent, MouseScrollingEvent, PipelineBlend,
    PipelineQuad, RegisterClientCommandsEvent, RegisterRenderPipelinesEvent, Registrar,
    RegistrationContext, RenderPipeline, RenderPipelineRef, ScreenCharTypedPreEvent,
    ScreenKeyPressedPreEvent, ScreenKeyReleasedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenMouseButtonReleasedPreEvent, ScreenMouseDraggedPreEvent, ScreenMouseScrolledPreEvent,
    ScreenRenderPostEvent, ScreenTransparentBackgroundEvent, SubmitCustomGeometryEvent, Text,
    WorldDepth,
};
use screens::SLOTS;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use walls::{Place, Wall};

/// This mod's id, as its own screen is opened with.
const MOD_ID: &str = "wincraft";
/// How far away a screen still takes clicks, in blocks.
const REACH: f64 = 32.0;
/// GLFW's Control modifier bit.
const CONTROL: u32 = 2;

#[derive(Default)]
struct Slot {
    /// The screen this slot shows, and what it shows on it.
    wall: Option<Wall>,
    source: Option<Source>,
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
    /// The window chosen for each screen block of the world in play.
    sources: HashMap<Place, Source>,
    /// The screens the screen blocks make, and which one each block belongs to.
    walls: Vec<Wall>,
    wall_of: HashMap<Place, usize>,
    /// The screen spot under the crosshair, as last seen.
    aim: Option<Spot>,
    /// The window buttons held down by the player, and the screen they went to.
    held: [bool; 3],
    held_slot: Option<usize>,
    control: Option<Control>,
    /// The menu choosing what a screen shows, while it is open.
    menu: Option<Menu>,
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
            sources: HashMap::new(),
            walls: Vec::new(),
            wall_of: HashMap::new(),
            aim: None,
            held: [false; 3],
            held_slot: None,
            control: None,
            menu: None,
            keyboard: None,
            sensitivity: 1.0,
        }
    }
}

#[derive(Default)]
struct WinCraft(Mutex<State>);

/// Whether a slot may take a screen and its source, in one pass of `State::assign_slots`.
type Fits = dyn Fn(&Slot, &Wall, &Source) -> bool;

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
    ConfigPath::new(&format!("{key}.blocs.txt")).ok()
}

fn say(host: &mut dyn ClientHost, line: impl Into<String>) {
    let _ = host.chat_line(Text::literal(format!("[WinCraft] {}", line.into())));
}

/// Whether the player holds Shift: then a screen block acts as a block.
fn sneaking(host: &dyn ClientHost) -> bool {
    host.local_player()
        .and_then(|player| player.entity().is_shift_key_down(host))
        .unwrap_or(false)
}

const HELP: &[&str] = &[
    "Pose des blocs « Écran WinCraft » côte à côte : ils forment un seul écran.",
    "Clic droit sur un écran vide (ou Maj + clic droit) : choisir la fenêtre affichée.",
    "Vise un écran : clic gauche/droit et molette vont à la fenêtre. Maj : agir sur le bloc (casser, poser).",
    "Clic molette sur un écran : prendre le contrôle (souris + clavier). Échap pour rendre la main.",
    "/wincraft windows  ·  /wincraft list  ·  /wincraft source <titre|monitor N>  ·  /wincraft clear",
    "/wincraft fps <1-60>  ·  /wincraft sensitivity <x>",
];

impl State {
    /// Shows `shown` (a screen and its source) in `slot`, keeping the feed when the source stays.
    fn set_slot(&mut self, slot: usize, shown: Option<(Wall, Source)>) {
        let entry = &mut self.slots[slot];
        let source = shown.as_ref().map(|(_, s)| s.clone());
        if entry.source != source {
            entry.feed = source.clone().map(Feed::start);
            entry.uploaded = 0;
            entry.aspect = None;
            entry.area = None;
            entry.size = (0, 0);
            entry.source = source;
        }
        entry.wall = shown.map(|(w, _)| w);
        if entry.wall.is_none() {
            if self.control.as_ref().is_some_and(|c| c.slot == slot) {
                self.release_all();
                self.control = None;
            }
            if self.aim.is_some_and(|a| a.slot == slot) {
                self.aim = None;
            }
        }
    }

    fn save(&self, host: &dyn ClientHost) {
        let Some(file) = &self.file else { return };
        if let Err(error) = host
            .data_files()
            .write(file, walls::save_sources(&self.sources).as_bytes())
        {
            eprintln!("wincraft: could not save the screens: {error}");
        }
    }

    /// Follow the world in play: load its choices when it changes, stop every feed on leaving.
    fn follow_world(&mut self, host: &dyn ClientHost) {
        let file = world_file(host);
        if file == self.file {
            return;
        }
        self.sources = match &file {
            Some(path) => match host.data_files().read(path) {
                Ok(bytes) => walls::load_sources(&String::from_utf8_lossy(&bytes)),
                Err(ConfigFileError::NotFound) => HashMap::new(),
                Err(error) => {
                    eprintln!("wincraft: could not read the screens: {error}");
                    HashMap::new()
                }
            },
            None => HashMap::new(),
        };
        self.file = file;
        with_seen(|seen| seen.clear());
        self.walls.clear();
        self.wall_of.clear();
        for slot in 0..SLOTS {
            self.set_slot(slot, None);
        }
        self.aim = None;
        self.control = None;
        self.menu = None;
    }

    /// Works the screens out again when screen blocks came or went.
    fn refresh_walls(&mut self) {
        let facings = with_seen(|seen| {
            std::mem::take(&mut seen.changed).then(|| seen.facings())
        });
        let Some(facings) = facings else { return };
        self.walls = walls::walls(&facings);
        self.wall_of = self
            .walls
            .iter()
            .enumerate()
            .flat_map(|(i, w)| w.blocks.iter().map(move |p| ((w.dimension.clone(), *p), i)))
            .collect();
    }

    /// Gives the slots to the nearest screens of this dimension that show something, keeping a
    /// slot (and its feed) on the screen it already shows where it can.
    fn assign_slots(&mut self, host: &dyn ClientHost) {
        let dimension = host.dimension().to_owned();
        let eye = host.camera().map_or([0.0; 3], |c| c.position);
        let distance = |w: &Wall| (0..3).map(|i| (w.center[i] - eye[i]).powi(2)).sum::<f64>();
        let mut wanted: Vec<(Wall, Source)> = self
            .walls
            .iter()
            .filter(|w| w.dimension == dimension)
            .filter_map(|w| Some((w.clone(), w.source(&self.sources)?)))
            .collect();
        wanted.sort_by(|a, b| distance(&a.0).total_cmp(&distance(&b.0)));
        wanted.truncate(SLOTS);
        let mut plan: [Option<(Wall, Source)>; SLOTS] = Default::default();
        // The same screen with the same source, then the same source, then any free slot.
        let passes: [&Fits; 3] = [
            &|slot, wall, source| slot.source.as_ref() == Some(source) && slot.wall.as_ref().map(|w| &w.blocks) == Some(&wall.blocks),
            &|slot, _, source| slot.source.as_ref() == Some(source),
            &|_, _, _| true,
        ];
        for pass in passes {
            wanted.retain(|(wall, source)| {
                let free = (0..SLOTS).find(|&i| plan[i].is_none() && pass(&self.slots[i], wall, source));
                match free {
                    Some(i) => {
                        plan[i] = Some((wall.clone(), source.clone()));
                        false
                    }
                    None => true,
                }
            });
        }
        for (slot, shown) in plan.into_iter().enumerate() {
            let same = match (&shown, &self.slots[slot]) {
                (Some((w, s)), entry) => entry.source.as_ref() == Some(s) && entry.wall.as_ref() == Some(w),
                (None, entry) => entry.wall.is_none() && entry.source.is_none(),
            };
            if !same {
                self.set_slot(slot, shown);
            }
        }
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

    /// The screen spot under the crosshair: the nearest picture of this dimension the sight line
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
                let wall = entry.wall.as_ref()?;
                if wall.dimension != dimension {
                    return None;
                }
                let aspect = entry.aspect?;
                let (distance, uv) = wall.screen(aspect).hit(eye, dir, aspect, REACH)?;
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

    /// The screen whose block is under the crosshair, and whether the crosshair is on its front.
    fn targeted_wall(&self, host: &dyn ClientHost) -> Option<(usize, bool)> {
        let Some(CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target() else {
            return None;
        };
        let place = (host.dimension().to_owned(), [pos.x, pos.y, pos.z]);
        let wall = *self.wall_of.get(&place)?;
        Some((wall, hit.face == self.walls[wall].facing.normal))
    }

    /// Opens the menu choosing what screen `wall` shows.
    fn open_menu(&mut self, host: &mut dyn ClientHost, wall: usize) -> bool {
        if !host.mod_screen_open(MOD_ID) {
            return false;
        }
        self.release_all();
        self.control = None;
        self.keyboard = None;
        let w = &self.walls[wall];
        let blocks = w.blocks.iter().map(|p| (w.dimension.clone(), *p)).collect();
        let current = w.source(&self.sources);
        self.menu = Some(Menu::new(
            blocks,
            capture::window_titles(),
            capture::monitor_count(),
            current,
        ));
        true
    }

    /// Sets (or clears) what the screen made of `blocks` shows.
    fn set_source(&mut self, host: &dyn ClientHost, blocks: &[Place], source: Option<Source>) {
        for place in blocks {
            match &source {
                Some(source) => {
                    self.sources.insert(place.clone(), source.clone());
                }
                None => {
                    self.sources.remove(place);
                }
            }
        }
        self.save(host);
    }

    /// Acts on the menu's choice; false keeps the menu open (nothing typed yet).
    fn choose(&mut self, host: &mut dyn ClientHost, choice: Choice) -> bool {
        let Some(menu) = self.menu.as_ref() else { return true };
        let blocks = menu.blocks.clone();
        let source = match choice {
            Choice::Show(source) => Some(source),
            Choice::Typed => match menu.typed().and_then(|t| Source::parse(&t)) {
                Some(source) => Some(source),
                None => return false,
            },
            Choice::Clear => None,
            Choice::Close => return true,
        };
        let text = source.as_ref().map(Source::text);
        self.set_source(host, &blocks, source);
        match text {
            Some(text) => say(host, format!("l'écran affiche : {text}")),
            None => say(host, "l'écran n'affiche plus rien"),
        }
        true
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
            word @ ("source" | "clear") => {
                let source = if word == "source" { Some(rest_source(line, 2)?) } else { None };
                let (wall, _) = state
                    .targeted_wall(host)
                    .ok_or("vise un bloc d'écran WinCraft")?;
                let w = &state.walls[wall];
                let blocks: Vec<Place> = w.blocks.iter().map(|p| (w.dimension.clone(), *p)).collect();
                let text = source.as_ref().map(Source::text);
                state.set_source(host, &blocks, source);
                match text {
                    Some(text) => say(host, format!("l'écran affiche : {text}")),
                    None => say(host, "l'écran n'affiche plus rien"),
                }
            }
            "list" => {
                let dimension = host.dimension().to_owned();
                let lines: Vec<String> = state
                    .walls
                    .iter()
                    .filter(|w| w.dimension == dimension)
                    .map(|w| {
                        let [x, y, z] = w.center.map(|v| v.floor() as i64);
                        let shown = match w.source(&state.sources) {
                            Some(source) => {
                                let live = state.slots.iter().any(|s| s.wall.as_ref() == Some(w) && s.aspect.is_some());
                                let live = if live { "en direct" } else { "pas de signal" };
                                format!("{} ({live})", source.text())
                            }
                            None => "rien".to_owned(),
                        };
                        format!("• {}×{} à {x} {y} {z} : {shown}", w.columns, w.rows)
                    })
                    .collect();
                if lines.is_empty() {
                    say(host, "aucun écran dans cette dimension (ou trop loin)");
                }
                for line in lines {
                    say(host, line);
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

    /// True when this mod's own screen (the menu, or control mode) is the open screen.
    fn own_screen(host: &dyn ClientHost, screen_id: &str) -> bool {
        screen_id == "mod" && host.mod_screen() == Some(MOD_ID)
    }
}

#[mod_api::horizon_mod]
impl Hooks for WinCraft {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = r.block_entity_type("ecran").blocks(&[BLOCK_ID]).build();
        if let Err(error) = r.block_entity_part(&kind, block::Ecran) {
            eprintln!("wincraft: the screen block's part was refused: {error:?}");
        }
    }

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

    /// A screen block broken (or replaced) is gone at once, not a few ticks later.
    fn client_block_changed(&self, _: &dyn ClientHost, event: &mut ClientBlockChangedEvent<'_>) {
        let place = (event.dimension.to_owned(), [event.pos.x, event.pos.y, event.pos.z]);
        let (old, new) = (event.old.block(), event.new.block());
        with_seen(|seen| {
            if seen.key.as_ref().is_some_and(|key| *key == old && *key != new) {
                seen.forget(&place);
            }
        });
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let mut state = self.0.lock().unwrap();
        state.follow_world(host);
        if !host.is_paused() {
            with_seen(|seen| seen.level_ticked());
        }
        state.refresh_walls();
        state.assign_slots(host);
        if state.menu.is_some() {
            if host.mod_screen() != Some(MOD_ID) {
                // Escape closed it.
                state.menu = None;
            } else if let Some(choice) = state.menu.as_mut().and_then(|m| m.chosen.take()) {
                if state.choose(host, choice) {
                    state.menu = None;
                    host.mod_screen_close(MOD_ID);
                }
            }
            return;
        }
        if state.control.is_some() {
            let gone = state.control.as_ref().is_some_and(|c| state.slots[c.slot].wall.is_none());
            if host.mod_screen() == Some(MOD_ID) && !gone {
                // Keep the pointer grabbed (a focus loss frees it).
                host.mod_screen_grab_pointer(MOD_ID, true);
            } else {
                // The control screen closed (Escape), or the screen went: hand everything back.
                state.release_all();
                state.control = None;
                state.keyboard = None;
                if gone {
                    host.mod_screen_close(MOD_ID);
                }
            }
            return;
        }
        // Hover: the window sees the pointer move under the crosshair.
        let aim = if sneaking(host) { None } else { state.find_aim(host) };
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
        let sneaking = sneaking(host);
        // Right click on the front of a screen that shows nothing, or Shift + right click on
        // any screen: the menu.
        if button == Button::Right {
            if let Some((wall, true)) = state.targeted_wall(host) {
                let empty = state.walls[wall].source(&state.sources).is_none();
                if (sneaking || empty) && state.open_menu(host, wall) {
                    return Flow::Cancel;
                }
            }
        }
        // Shift: the block is a block (break it, place against it).
        if sneaking {
            return Flow::Continue;
        }
        let Some(spot) = state.find_aim(host) else {
            // The bands around a picture belong to the screen too: no breaking or placing there
            // by mistake (Shift does it on purpose).
            if let Some((wall, true)) = state.targeted_wall(host)
                && state.walls[wall].source(&state.sources).is_some()
            {
                return Flow::Cancel;
            }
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
        if sneaking(host) {
            return Flow::Continue;
        }
        let state = self.0.lock().unwrap();
        let Some(spot) = state.find_aim(host) else {
            return Flow::Continue;
        };
        if let Some(area) = state.area(spot.slot) {
            input::wheel(&area, spot.uv, event.scroll, state.held);
        }
        Flow::Cancel
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if !Self::own_screen(host, event.screen.id) {
            return;
        }
        let mouse = event.screen.mouse;
        // `try_lock`: never wait on a hook that opened this screen while holding the state.
        if let Ok(mut state) = self.0.try_lock()
            && let Some(menu) = state.menu.as_mut()
        {
            menu.draw(&mut *event.draw, host, mouse);
        }
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if !Self::own_screen(host, event.screen.id) {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        if let Some(menu) = state.menu.as_mut() {
            let (at, button, modifiers) = (event.screen.mouse, event.button, event.modifiers);
            menu.input(|w| w.mouse_pressed(host, at, button, modifiers));
            return Flow::Cancel;
        }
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
        if !Self::own_screen(host, event.screen.id) {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        if let Some(menu) = state.menu.as_mut() {
            let button = event.button;
            menu.input(|w| w.mouse_released(button));
            return Flow::Cancel;
        }
        if let (Some(control), Some(button)) = (&state.control, Button::from_glfw(event.button)) {
            let spot = Spot { slot: control.slot, uv: control.pointer };
            if state.held[button.index()] {
                state.button(spot, button, false);
            }
        }
        Flow::Cancel
    }

    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        if !Self::own_screen(host, event.screen.id) {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        if let Some(menu) = state.menu.as_mut() {
            let (at, button) = (event.screen.mouse, event.button);
            menu.input(|w| w.mouse_dragged(host, at, button));
        }
        Flow::Cancel
    }

    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        if !Self::own_screen(host, event.screen.id) {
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
        // Escape closes the menu or the control screen as any screen: the game takes it.
        if !Self::own_screen(host, event.screen.id) || event.key == "key.keyboard.escape" {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        if let Some(menu) = state.menu.as_mut() {
            if matches!(event.key, "key.keyboard.enter" | "key.keyboard.keypad.enter") {
                menu.submit();
            } else {
                let (key, modifiers) = (event.key, event.modifiers);
                menu.input(|w| w.key_pressed(host, key, modifiers));
            }
            return Flow::Cancel;
        }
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
        if !Self::own_screen(host, event.screen.id) {
            return Flow::Continue;
        }
        let state = self.0.lock().unwrap();
        if state.menu.is_some() {
            return Flow::Cancel;
        }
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
        if !Self::own_screen(host, event.screen.id) {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        if let Some(menu) = state.menu.as_mut() {
            let c = event.c;
            menu.input(|w| w.char_typed(host, c));
            return Flow::Cancel;
        }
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
        // The menu keeps it, for its text.
        if event.screen == "mod"
            && host.mod_screen() == Some(MOD_ID)
            && self.0.try_lock().map_or(true, |state| state.control.is_some())
        {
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
            let (Some(wall), Some(pipeline)) = (&slot.wall, slot.pipeline) else {
                continue;
            };
            if wall.dimension != dimension {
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
            // No picture yet: the "no signal" lines fill the whole rectangle.
            let aspect = slot.aspect.unwrap_or(f64::from(wall.rows) / f64::from(wall.columns));
            let corners = wall.screen(aspect).corners(aspect);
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
    fn commands_read_their_sources() {
        assert_eq!(
            rest_source("wincraft source Figure 1 - MATLAB", 2),
            Ok(Source::Window("Figure 1 - MATLAB".into()))
        );
        assert_eq!(rest_source("wincraft source monitor 2", 2), Ok(Source::Monitor(2)));
        assert!(rest_source("wincraft source", 2).is_err());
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

    #[test]
    fn a_screen_that_goes_away_lets_go_of_its_slot_and_its_control() {
        let mut state = State::default();
        let wall = walls::walls(
            &[(("d".to_owned(), [0, 0, 0]), walls::Facing::from_properties("south", "north").unwrap())]
                .into_iter()
                .collect(),
        )
        .remove(0);
        state.slots[0].wall = Some(wall);
        state.slots[0].source = Some(Source::Monitor(1));
        state.control = Some(Control { slot: 0, pointer: [0.5, 0.5], motion: None });
        state.set_slot(0, None);
        assert!(state.slots[0].wall.is_none() && state.slots[0].source.is_none());
        assert!(state.control.is_none());
    }
}
