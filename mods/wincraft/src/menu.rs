//! The menu a right click on a screen opens: which window, or which monitor, it shows.

use crate::capture::Source;
use crate::walls::Place;
use mod_api::client::widgets::{Button, Outcome, TextField, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, Text};

/// What a button of the menu does.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Show(Source),
    /// Show the window whose title contains the text typed in the field.
    Typed,
    /// Show nothing.
    Clear,
    Close,
}

/// The menu, for the screen whose blocks are `blocks`.
pub struct Menu {
    pub blocks: Vec<Place>,
    titles: Vec<String>,
    monitors: usize,
    current: Option<Source>,
    widgets: Option<Built>,
    /// A choice was made: the next client tick acts on it and closes the menu.
    pub chosen: Option<Choice>,
}

struct Built {
    widgets: Widgets,
    field: WidgetId,
    buttons: Vec<(WidgetId, Choice)>,
    /// Where the title and the hint are written.
    title_at: [f32; 2],
    hint_at: Option<[f32; 2]>,
    hidden: usize,
}

/// Longest window title on a button, in characters.
const TITLE_CHARS: usize = 48;
const ROW: f32 = 22.0;
const WIDTH: f32 = 300.0;

fn shorten(title: &str) -> String {
    if title.chars().count() <= TITLE_CHARS {
        title.to_owned()
    } else {
        let cut: String = title.chars().take(TITLE_CHARS - 1).collect();
        format!("{cut}…")
    }
}

impl Menu {
    pub fn new(blocks: Vec<Place>, titles: Vec<String>, monitors: usize, current: Option<Source>) -> Self {
        Self {
            blocks,
            titles,
            monitors,
            current,
            widgets: None,
            chosen: None,
        }
    }

    /// Lays the widgets out on a GUI `size` big: a field to type a piece of a title, a row of
    /// monitors, the windows (as many as fit), then Clear and Close.
    fn build(&self, size: [f32; 2]) -> Built {
        let x = (size[0] / 2.0 - WIDTH / 2.0).floor();
        let mut y = 16.0;
        let title_at = [x, y];
        y += 14.0;
        let mut widgets = Widgets::new();
        let mut buttons = Vec::new();
        let field = widgets.add_text_field(TextField::new([x, y, WIDTH - 80.0, 20.0], 128));
        if let (Some(Source::Window(text)), Some(f)) = (&self.current, widgets.text_field_mut(field)) {
            f.set_value(text);
        }
        let id = widgets.add_button(Button::new([x + WIDTH - 76.0, y, 76.0, 20.0], Text::literal("Afficher")));
        buttons.push((id, Choice::Typed));
        y += ROW + 4.0;
        // Monitors, side by side.
        let monitors = self.monitors.clamp(0, 4);
        if monitors > 0 {
            let w = (WIDTH - 4.0 * (monitors as f32 - 1.0)) / monitors as f32;
            for n in 1..=monitors {
                let at = x + (n as f32 - 1.0) * (w + 4.0);
                let label = if monitors == 1 { "Écran entier".to_owned() } else { format!("Écran {n}") };
                let id = widgets.add_button(Button::new([at, y, w, 20.0], Text::literal(label)));
                buttons.push((id, Choice::Show(Source::Monitor(n))));
            }
            y += ROW;
        }
        // Windows, as many as leave room for the last row.
        let room = ((size[1] - y - ROW - 8.0) / ROW).floor().max(0.0) as usize;
        let shown = self.titles.len().min(room);
        for title in &self.titles[..shown] {
            let id = widgets.add_button(Button::new([x, y, WIDTH, 20.0], Text::literal(shorten(title))));
            buttons.push((id, Choice::Show(Source::Window(title.clone()))));
            y += ROW;
        }
        let hidden = self.titles.len() - shown;
        let hint_at = (hidden > 0).then_some([x, y + 2.0]);
        if hidden > 0 {
            y += 12.0;
        }
        y += 4.0;
        let half = (WIDTH - 4.0) / 2.0;
        let id = widgets.add_button(Button::new([x, y, half, 20.0], Text::literal("Vider l'écran")));
        buttons.push((id, Choice::Clear));
        let id = widgets.add_button(Button::new([x + half + 4.0, y, half, 20.0], Text::literal("Fermer")));
        buttons.push((id, Choice::Close));
        Built {
            widgets,
            field,
            buttons,
            title_at,
            hint_at,
            hidden,
        }
    }

    pub fn draw(&mut self, draw: &mut dyn DrawContext, host: &dyn ClientHost, mouse: [f32; 2]) {
        let size = draw.size();
        if self.widgets.is_none() {
            self.widgets = Some(self.build(size));
        }
        let Some(built) = self.widgets.as_mut() else { return };
        draw.fill([0.0, 0.0, size[0], size[1]], 0x9000_0000);
        let now = match &self.current {
            Some(source) => format!("Écran WinCraft — affiche : {}", shorten(&source.text())),
            None => "Écran WinCraft — choisis ce qu'il affiche".to_owned(),
        };
        draw.text(&now, built.title_at, 0xFFFF_FFFF, true);
        if let Some(at) = built.hint_at {
            let hint = format!("… et {} autres : tape un morceau du titre en haut", built.hidden);
            draw.text(&hint, at, 0xFFA0_A0A0, true);
        }
        // A refused label is not drawn; the menu stays usable.
        let _ = built.widgets.draw(draw, host, mouse);
    }

    /// Hands one input to the widgets; true when one of them took it.
    pub fn input(&mut self, input: impl FnOnce(&mut Widgets) -> Outcome) -> bool {
        let Some(built) = self.widgets.as_mut() else { return false };
        let outcome = input(&mut built.widgets);
        if let Outcome::Pressed(id) = outcome
            && let Some((_, choice)) = built.buttons.iter().find(|(b, _)| *b == id)
        {
            self.chosen = Some(choice.clone());
        }
        outcome.handled()
    }

    /// Enter in the field shows what it holds.
    pub fn submit(&mut self) {
        self.chosen = Some(Choice::Typed);
    }

    /// The text typed in the field.
    pub fn typed(&self) -> Option<String> {
        let built = self.widgets.as_ref()?;
        let text = built.widgets.text_field(built.field)?.value().trim().to_owned();
        (!text.is_empty()).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_titles_are_cut_with_an_ellipsis() {
        assert_eq!(shorten("MATLAB R2026b"), "MATLAB R2026b");
        let long = "x".repeat(100);
        let short = shorten(&long);
        assert_eq!(short.chars().count(), TITLE_CHARS);
        assert!(short.ends_with('…'));
    }
}
