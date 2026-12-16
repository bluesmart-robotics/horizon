//! Desk Panel: a Windows window shown live on a panel in the world.
//!
//! A prototype of one idea: the window's picture, taken on a thread of the mod's own, drawn on
//! a quad standing in the world. One panel, no input yet. Commands, typed in chat:
//!
//! - `/deskpanel show <part of a window's title>`: a panel 3 blocks in front of you shows it;
//! - `/deskpanel list`: the windows that can be shown;
//! - `/deskpanel status`: why nothing shows, if nothing does;
//! - `/deskpanel hide`.
//!
//! The drawing is not in this crate: `src/mixins/world_drawn.rs` is compiled into the game's
//! render crate (a `[[native.mixin]]` of `horizon-mod.toml`) and reads [`shared`].
#[cfg(windows)]
mod capture;
pub mod panel;
pub mod shared;
mod worker;

use mod_api::{
    ClientHost, ClientLevelUnloadEvent, Command, CommandEvent, Flow, Hooks,
    RegisterClientCommandsEvent, Text,
};

/// How far in front of the player a panel is placed, and how wide it is, in blocks.
const DISTANCE: f64 = 3.0;
const WIDTH: f64 = 4.0;
/// How many windows `list` names.
const LISTED: usize = 12;

#[derive(Default)]
struct Mod;

/// One line in the player's own chat.
fn say(host: &mut dyn ClientHost, line: impl Into<String>) {
    let _ = host.chat_line(Text::literal(line.into()));
}

/// What follows `deskpanel` in a command line, if it is ours.
fn ours(command: &str) -> Option<&str> {
    let rest = command.trim().strip_prefix("deskpanel")?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}

#[cfg(windows)]
fn window_titles() -> Vec<String> {
    capture::windows().into_iter().map(|w| w.title).collect()
}

#[cfg(not(windows))]
fn window_titles() -> Vec<String> {
    Vec::new()
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register_client_commands(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        for usage in [
            "deskpanel show <title:text>",
            "deskpanel list",
            "deskpanel status",
            "deskpanel hide",
        ] {
            event.commands.push(Command::new(usage));
        }
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let Some(rest) = ours(event.command) else {
            return Flow::Continue;
        };
        let (word, argument) = rest.split_once(' ').unwrap_or((rest, ""));
        match (word, argument.trim()) {
            ("show", title) if !title.is_empty() => match host.camera() {
                Some(camera) => {
                    let panel = panel::Panel::facing(camera.position, camera.yaw, DISTANCE, WIDTH);
                    shared::show(title, panel);
                    worker::start();
                    say(host, format!("Desk Panel: showing \"{title}\""));
                }
                None => say(host, "Desk Panel: join a world first"),
            },
            ("list", "") => {
                let titles = window_titles();
                if titles.is_empty() {
                    say(host, "Desk Panel: no window to show");
                }
                for title in titles.iter().take(LISTED) {
                    say(host, format!("  {title}"));
                }
                if titles.len() > LISTED {
                    say(host, format!("  and {} more", titles.len() - LISTED));
                }
            }
            ("status", "") => {
                let line = match (shared::target(), shared::drawn(), shared::last_note()) {
                    (None, _, _) => "no panel".to_owned(),
                    (Some(_), _, Some(note)) => note,
                    (Some(_), Some((_, frame)), None) => {
                        format!("showing {} x {} pixels", frame.width, frame.height)
                    }
                    (Some(_), None, None) => "waiting for the first picture".to_owned(),
                };
                say(host, format!("Desk Panel: {line}"));
            }
            ("hide", "") => {
                shared::hide();
                say(host, "Desk Panel: hidden");
            }
            _ => say(
                host,
                "Desk Panel: /deskpanel show <title> | list | status | hide",
            ),
        }
        Flow::Cancel
    }

    /// The panel stood in the world that was left.
    fn client_level_unload(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut ClientLevelUnloadEvent<'_>,
    ) {
        shared::hide();
    }
}

#[cfg(test)]
mod tests {
    use super::ours;

    #[test]
    fn only_the_mods_own_command_is_taken() {
        assert_eq!(ours("deskpanel show Notepad"), Some("show Notepad"));
        assert_eq!(ours("deskpanel"), Some(""));
        assert_eq!(ours("  deskpanel   hide "), Some("hide"));
        // Another mod's command that only starts the same way, and the game's own.
        assert_eq!(ours("deskpanels show x"), None);
        assert_eq!(ours("time set day"), None);
    }
}
