//! MonoView for Horizon: shows a window of this computer (MATLAB, one of its figures, a
//! browser...) or a whole monitor live on a panel hanging in the world.
//!
//! Look at a block face and type `/monoview place 1 4 Figure 1`: slot 1 gets a screen 4 blocks
//! wide on that face, showing the window whose title contains "Figure 1". `/monoview help`
//! lists the rest.
//!
//! Each of the four slots is a render pipeline of its own, whose buffer holds the slot's latest
//! picture; `screen.wgsl` reads it. Capture runs on a thread per screen, off the game thread.

mod capture;
mod screens;

use capture::{BUFFER_BYTES, Feed, Source};
use mod_api::{
    ClientHost, ClientResourcesReloadedEvent, ClientSetupEvent, ClientTickPostEvent, Command,
    CommandEvent, ConfigFileError, ConfigPath, CrosshairTarget, Flow, Hooks, Identifier,
    PipelineBlend, PipelineQuad, RegisterClientCommandsEvent, RegisterRenderPipelinesEvent,
    RegistrationContext, RenderPipeline, RenderPipelineRef, SubmitCustomGeometryEvent, Text,
    WorldDepth,
};
use screens::{SLOTS, Screen};
use std::sync::Mutex;
use std::sync::atomic::Ordering;

/// What a slot needs between frames.
#[derive(Default)]
struct Slot {
    screen: Option<Screen>,
    feed: Option<Feed>,
    pipeline: Option<RenderPipelineRef>,
    /// The feed generation last written into the buffer.
    uploaded: u64,
    /// The shape (height / width) of the picture in the buffer.
    aspect: Option<f64>,
}

#[derive(Default)]
struct State {
    slots: [Slot; SLOTS],
    /// The save file of the world in play; `None` outside a world.
    file: Option<ConfigPath>,
}

#[derive(Default)]
struct MonoView(Mutex<State>);

fn pipeline_id(slot: usize) -> Identifier {
    Identifier::parse(&format!("monoview:screen_{slot}")).expect("a valid id")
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
    let _ = host.chat_line(Text::literal(format!("[MonoView] {}", line.into())));
}

const HELP: &[&str] = &[
    "/monoview windows : les fenêtres ouvertes que tu peux afficher",
    "/monoview place <1-4> <largeur> <titre|monitor N> : écran sur la face visée",
    "/monoview source <1-4> <titre|monitor N> : changer ce qu'il montre",
    "/monoview size <1-4> <largeur> : changer sa largeur (en blocs)",
    "/monoview remove <1-4>  ·  /monoview list  ·  /monoview fps <1-60>",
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
        }
        entry.screen = screen;
    }

    fn save(&self, host: &dyn ClientHost) {
        let Some(file) = &self.file else { return };
        let screens: [Option<Screen>; SLOTS] =
            std::array::from_fn(|i| self.slots[i].screen.clone());
        if let Err(error) = host
            .data_files()
            .write(file, screens::save(&screens).as_bytes())
        {
            eprintln!("monoview: could not save the screens: {error}");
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
                    eprintln!("monoview: could not read the screens: {error}");
                    Default::default()
                }
            },
            None => Default::default(),
        };
        self.file = file;
        for (slot, screen) in loaded.into_iter().enumerate() {
            self.set_screen(slot, screen);
        }
    }

    fn resolve_pipelines(&mut self, host: &dyn ClientHost) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            slot.pipeline = host.render_assets().render_pipeline(&pipeline_id(i)).ok();
            if slot.pipeline.is_none() {
                eprintln!("monoview: pipeline {} is not available", pipeline_id(i));
            }
            // A fresh build starts with empty buffers: upload the picture again.
            slot.uploaded = 0;
        }
    }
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

impl MonoView {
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
            _ => {
                for line in HELP {
                    say(host, *line);
                }
            }
        }
        Ok(())
    }
}

#[mod_api::horizon_mod]
impl Hooks for MonoView {
    fn register_render_pipelines(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterRenderPipelinesEvent<'_>,
    ) {
        let shader = Identifier::parse("monoview:screen").expect("a valid id");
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
        event.commands.push(Command::new("monoview"));
        event.commands.push(Command::new("monoview <args:text>"));
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let line = event.command.trim();
        if line != "monoview" && !line.starts_with("monoview ") {
            return Flow::Continue;
        }
        if let Err(error) = self.run(host, line) {
            say(host, error);
        }
        Flow::Cancel
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        self.0.lock().unwrap().follow_world(host);
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        let dimension = host.dimension();
        let mut state = self.0.lock().unwrap();
        for slot in &mut state.slots {
            let (Some(screen), Some(pipeline)) = (&slot.screen, slot.pipeline) else {
                continue;
            };
            if screen.dimension != dimension {
                continue;
            }
            // Upload the newest picture once, when it changed.
            if let Some(feed) = &slot.feed {
                let (generation, frame) = feed.latest();
                if generation != slot.uploaded {
                    let (w, h) = frame.as_ref().map_or((0, 0), |f| (f.width, f.height));
                    let mut header = [0u8; 16];
                    header[0..4].copy_from_slice(&w.to_le_bytes());
                    header[4..8].copy_from_slice(&h.to_le_bytes());
                    let written = event
                        .draw
                        .write_pipeline_buffer(pipeline, 0, 0, &header)
                        .and_then(|()| match &frame {
                            Some(f) => event.draw.write_pipeline_buffer(pipeline, 0, 16, &f.rgba),
                            None => Ok(()),
                        });
                    match written {
                        Ok(()) => {
                            slot.uploaded = generation;
                            slot.aspect = frame.map(|f| f64::from(f.height) / f64::from(f.width));
                        }
                        Err(error) => eprintln!("monoview: picture not uploaded: {error:?}"),
                    }
                }
            }
            let corners = screen.corners(slot.aspect.unwrap_or(9.0 / 16.0));
            if let Err(error) = event
                .draw
                .pipeline_quads(pipeline, &[PipelineQuad::spanning(corners, 0xFFFF_FFFF)])
            {
                eprintln!("monoview: screen not drawn: {error:?}");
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
            rest_source("monoview place 1 4 Figure 1 - MATLAB", 4),
            Ok(Source::Window("Figure 1 - MATLAB".into()))
        );
        assert_eq!(rest_source("monoview source 2 monitor 2", 3), Ok(Source::Monitor(2)));
        assert!(rest_source("monoview place 1 4", 4).is_err());
    }
}
