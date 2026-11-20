//! The game menu: the save slots, starting a new game, and leaving.
//!
//! The game has always had exactly one save file behind F5/F9, which meant a
//! quick save before a risky split overwrote the run from an hour ago, and an
//! autosave at the turn of the season overwrote both. This window puts the
//! saves in front of the player instead: a row per slot, with what is in it,
//! and a save/load/clear on each.

use super::colors;
use egui::{Color32, RichText};

use crate::app::{App, SaveSlot, SlotInfo};
use crate::sim::MapKind;

/// The default procedural island size, matching [`App::with_seed`]'s.
const PROC_SIZE: (i32, i32) = (287, 170);

/// A destructive thing the player has asked for and not yet confirmed. Loading
/// over a game in progress and starting a new one both throw away everything
/// since the last save, so neither happens on a single click.
#[derive(Clone, Copy, PartialEq)]
enum Pending {
    Load(SaveSlot),
    Overwrite(SaveSlot),
    Clear(SaveSlot),
    NewGame,
}

/// The menu's own state: whether it's up, the slot listing it last read off
/// disk, and the new-game settings.
#[derive(Default)]
pub struct GameMenu {
    pub open: bool,
    /// Slot summaries, re-read whenever the menu opens or writes a file. Held
    /// rather than re-read each frame so the window isn't doing file I/O and
    /// gzip decoding sixty times a second.
    slots: Vec<SlotInfo>,
    /// Typed seed for a new game; empty means "pick one for me".
    seed_text: String,
    /// Which map a new game starts on.
    map: MapKind,
    pending: Option<Pending>,
}

/// What the host window should do once the menu is done with a frame.
#[derive(Clone, Copy, PartialEq)]
pub enum MenuAction {
    None,
    /// The player asked to leave; raise the usual save-before-quitting prompt.
    Quit,
    /// A game was loaded or started, so the camera and views should reset.
    GameChanged,
}

impl GameMenu {
    /// Open the menu, refreshing what it knows about the slots on disk.
    pub fn open(&mut self) {
        self.open = true;
        self.pending = None;
        self.refresh();
    }

    /// Re-read every slot's summary.
    pub fn refresh(&mut self) {
        self.slots = App::slot_infos();
    }

    /// Draw the menu, acting on `app` as the player clicks. Returns whatever the
    /// host window has to deal with itself.
    pub fn show(&mut self, ctx: &egui::Context, app: &mut App) -> MenuAction {
        if !self.open {
            return MenuAction::None;
        }
        let mut action = MenuAction::None;
        let mut close = false;
        let mut open = true;

        super::layout::window(ctx, "\u{1F41D} Game menu", 560.0)
            .id(egui::Id::new(if self.pending.is_some() {
                "game_confirmation"
            } else {
                "game_menu"
            }))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                if let Some(pending) = self.pending {
                    self.confirm_body(ui, app, pending, &mut action);
                    return;
                }
                self.slot_table(ui, app, &mut action);
                ui.separator();
                self.new_game_body(ui);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Keep playing").clicked() {
                        close = true;
                    }
                    // A web page can't close its own tab; leaving is the
                    // browser's job, with its own unsaved-progress warning.
                    if !cfg!(target_arch = "wasm32")
                        && ui.button("\u{1F6AA} Quit the game").clicked()
                    {
                        action = MenuAction::Quit;
                        close = true;
                    }
                });
            });

        if !open || close {
            self.open = false;
            self.pending = None;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            // Escape backs out of a confirmation first, then out of the menu, so
            // it never fires off the thing being confirmed.
            if self.pending.take().is_none() {
                self.open = false;
            }
        }
        action
    }

    /// One row per slot: what's in it, and what can be done with it.
    fn slot_table(&mut self, ui: &mut egui::Ui, app: &mut App, action: &mut MenuAction) {
        ui.label(
            RichText::new("Saved games")
                .strong()
                .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
        );
        ui.label(
            RichText::new(
                "The autosave is written for you when a season turns; the rest are yours.",
            )
            .weak(),
        );
        ui.add_space(4.0);

        let mut request: Option<Pending> = None;
        let mut save_now: Option<SaveSlot> = None;
        for info in &self.slots {
            let slot = info.slot;
            ui.push_id(slot.file_name(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add_sized(
                        egui::vec2(80.0, 20.0),
                        egui::Label::new(RichText::new(slot.label()).strong()),
                    );
                    if ui
                        .add_enabled(info.loadable(), egui::Button::new("Load"))
                        .clicked()
                    {
                        request = Some(Pending::Load(slot));
                    }
                    let writable = slot.player_writable();
                    let save = ui.add_enabled(writable, egui::Button::new("Save"));
                    if !writable {
                        save.on_hover_text("The game writes this one itself");
                    } else if save.clicked() {
                        // Only an occupied slot needs asking about.
                        if info.state.is_some() {
                            request = Some(Pending::Overwrite(slot));
                        } else {
                            save_now = Some(slot);
                        }
                    }
                    if ui
                        .add_enabled(info.state.is_some(), egui::Button::new("Clear"))
                        .clicked()
                    {
                        request = Some(Pending::Clear(slot));
                    }
                });
                let (summary, detail) = match &info.state {
                    Some(Ok(sum)) => (
                        sum.line(),
                        format!("{} \u{00b7} {} bees", sum.map_name(), sum.bees),
                    ),
                    Some(Err(why)) => (format!("Unreadable \u{2014} {why}"), String::new()),
                    None => ("Empty".to_owned(), String::new()),
                };
                ui.add(egui::Label::new(&summary).truncate())
                    .on_hover_text(summary);
                ui.add(egui::Label::new(RichText::new(&detail).weak()).truncate())
                    .on_hover_text(detail);
                ui.separator();
            });
        }

        if let Some(slot) = save_now {
            app.save_to_slot(slot);
            self.refresh();
            let _ = action;
        }
        if let Some(p) = request {
            self.pending = Some(p);
        }
    }

    /// The new-game controls: which map, and which seed.
    fn new_game_body(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("New game")
                .strong()
                .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Map:");
            ui.selectable_value(&mut self.map, MapKind::Tasmania, "Tasmania");
            ui.selectable_value(
                &mut self.map,
                MapKind::Procedural {
                    w: PROC_SIZE.0,
                    h: PROC_SIZE.1,
                },
                "Procedural island",
            )
            .on_hover_text("A noise-generated island, as an alternative coastline.");
            ui.selectable_value(&mut self.map, MapKind::TestMap, "Test map")
                .on_hover_text(
                    "A tiny sampler holding one tile of every kind, for checking \
                     every scene quickly. Species stay put all year, but they \
                     still only flower in their own season.",
                );
        });
        ui.horizontal(|ui| {
            ui.label("Seed:");
            ui.add(
                egui::TextEdit::singleline(&mut self.seed_text)
                    .desired_width(120.0)
                    .hint_text("random"),
            );
            if ui
                .button("\u{1F3B2}")
                .on_hover_text("Roll a seed")
                .clicked()
            {
                self.seed_text = random_seed().to_string();
            }
        });
        ui.label(
            RichText::new(
                "The same seed on the same map grows the same island, so a good run can be \
                 played again from the start.",
            )
            .weak(),
        );
        if ui.button("\u{1F331} Start a new game").clicked() {
            self.pending = Some(Pending::NewGame);
        }
    }

    /// The "are you sure" body, shown in place of the menu proper.
    fn confirm_body(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        pending: Pending,
        action: &mut MenuAction,
    ) {
        let (question, note, go) = match pending {
            Pending::Load(slot) => (
                format!("Load {}?", slot.label().to_lowercase()),
                "Everything since your last save is lost.",
                "Load it",
            ),
            Pending::Overwrite(slot) => (
                format!("Overwrite {}?", slot.label().to_lowercase()),
                "The game already in that slot is written over.",
                "Overwrite",
            ),
            Pending::Clear(slot) => (
                format!("Clear {}?", slot.label().to_lowercase()),
                "The saved game is deleted from disk.",
                "Clear it",
            ),
            Pending::NewGame => (
                "Start a new game?".to_string(),
                "Everything since your last save is lost. Your saved games are untouched.",
                "Start it",
            ),
        };
        ui.label(RichText::new(question).strong());
        ui.label(RichText::new(note).weak());
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button(go).clicked() {
                match pending {
                    Pending::Load(slot) => {
                        if app.load_from_slot(slot) {
                            *action = MenuAction::GameChanged;
                            self.open = false;
                        }
                    }
                    Pending::Overwrite(slot) => {
                        app.save_to_slot(slot);
                    }
                    Pending::Clear(slot) => app.delete_slot(slot),
                    Pending::NewGame => {
                        let seed = self.chosen_seed();
                        app.start_new_game(seed, self.map);
                        *action = MenuAction::GameChanged;
                        self.open = false;
                    }
                }
                self.refresh();
                self.pending = None;
            }
            if ui.button("Never mind").clicked() {
                self.pending = None;
            }
        });
    }

    /// The seed a new game would use: whatever was typed, or a fresh one.
    fn chosen_seed(&self) -> u32 {
        self.seed_text
            .trim()
            .parse::<u32>()
            .unwrap_or_else(|_| random_seed())
    }
}

/// A seed from the clock, matching how [`App::new`] picks one.
fn random_seed() -> u32 {
    // std's clock panics in the browser; `web_time` is std's own on native.
    use web_time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() ^ d.as_secs() as u32)
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A typed seed is used as typed; anything else rolls a fresh one, so the
    /// field can be left empty (or filled with nonsense) and still start a game.
    #[test]
    fn the_seed_field_falls_back_to_a_random_seed() {
        let mut menu = GameMenu {
            seed_text: "  4242 ".to_string(),
            ..Default::default()
        };
        assert_eq!(menu.chosen_seed(), 4242);
        menu.seed_text = "not a number".to_string();
        let a = menu.chosen_seed();
        assert!(a > 0, "an unparseable seed still yields one");
        menu.seed_text = String::new();
        assert!(menu.chosen_seed() > 0, "an empty field still yields one");
    }

    /// The slot description reads as one line, not a squeezed-up column of
    /// single words: a grid cell will shrink a wrapping label to nothing, so
    /// the menu tells it not to wrap.
    #[test]
    fn slot_descriptions_are_not_squashed() {
        use crate::app::{SaveSlot, SlotSummary};
        use crate::sim::{MapKind, Month, Season};

        let summary = SlotSummary {
            year: 3,
            month: Month::September,
            day_of_month: 1,
            season: Season::Spring,
            map: MapKind::Tasmania,
            wallet: 1250,
            apiaries: 2,
            hives: 6,
            bees: 41_000,
        };
        let line = summary.line();
        let mut menu = GameMenu {
            open: true,
            slots: vec![SlotInfo {
                slot: SaveSlot::Quick,
                state: Some(Ok(summary)),
            }],
            ..Default::default()
        };
        let mut app = App::new();

        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1600.0, 900.0),
            )),
            ..Default::default()
        };
        // Two passes: the first lays the window out and sizes it, the second
        // draws it at that size.
        let _ = ctx.run_ui(input.clone(), |ui| {
            menu.show(ui.ctx(), &mut app);
        });
        let output = ctx.run_ui(input, |ui| {
            menu.show(ui.ctx(), &mut app);
        });

        // Find the galley the description was laid out into and check it came
        // out on one line at close to its natural width.
        let mut found = None;
        let mut all: Vec<(String, f32)> = Vec::new();
        collect_text(&output.shapes, &mut |text: &egui::epaint::TextShape| {
            all.push((text.galley.job.text.clone(), text.galley.rect.width()));
            if text.galley.job.text.starts_with("Year 3") {
                found = Some(text.galley.rect.width());
            }
        });
        let width = found
            .unwrap_or_else(|| panic!("the description {line:?} was never drawn; saw {all:?}"));
        assert!(
            width > 200.0,
            "the slot description is squashed into {width}px"
        );
    }

    /// Walk the frame's shapes, including inside clipped/nested groups, handing
    /// every laid-out text run to `f`.
    fn collect_text(
        shapes: &[egui::epaint::ClippedShape],
        f: &mut impl FnMut(&egui::epaint::TextShape),
    ) {
        fn walk(shape: &egui::Shape, f: &mut impl FnMut(&egui::epaint::TextShape)) {
            match shape {
                egui::Shape::Text(t) => f(t),
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, f);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            walk(&cs.shape, f);
        }
    }

    /// Every slot maps to its own file, and only the autosave is off-limits to
    /// the player's own save button.
    #[test]
    fn slots_have_distinct_files() {
        let all = SaveSlot::all();
        let mut paths: Vec<String> = all.iter().map(|s| s.file_name()).collect();
        paths.sort();
        let count = paths.len();
        paths.dedup();
        assert_eq!(paths.len(), count, "no two slots share a file");
        assert!(!SaveSlot::Auto.player_writable());
        assert!(SaveSlot::Quick.player_writable());
        assert!(SaveSlot::Numbered(0).player_writable());
    }

    #[test]
    fn scrolled_menus_show_confirmations_and_can_return_without_touching_saves() {
        use crate::gui::control_tests::{click, context, input, settle, text_rect, wheel};
        let size = egui::vec2(360.0, 360.0);
        let ctx = context();
        let mut app = App::with_seed_map(42, MapKind::TestMap);
        let mut menu = GameMenu {
            open: true,
            slots: SaveSlot::all().into_iter().map(|slot| SlotInfo {
                slot,
                state: Some(Err("A long unreadable-save message that must not push the action buttons offscreen".into())),
            }).collect(),
            ..Default::default()
        };
        settle(&ctx, size, |ui| {
            menu.show(ui.ctx(), &mut app);
        });
        let bounds = ctx
            .memory(|m| m.area_rect(egui::Id::new("game_menu")))
            .unwrap();
        let mut out = settle(&ctx, size, |ui| {
            menu.show(ui.ctx(), &mut app);
        });
        for _ in 0..25 {
            if text_rect(&out, "🌱 Start a new game", size).is_some() {
                break;
            }
            out = ctx.run_ui(
                input(size, wheel(bounds.center(), egui::vec2(0.0, -80.0))),
                |ui| {
                    menu.show(ui.ctx(), &mut app);
                },
            );
        }
        let pos = text_rect(&out, "🌱 Start a new game", size)
            .expect("new-game button is unreachable")
            .center();
        let _ = ctx.run_ui(input(size, click(pos)), |ui| {
            menu.show(ui.ctx(), &mut app);
        });
        assert!(menu.pending == Some(Pending::NewGame));
        let out = settle(&ctx, size, |ui| {
            menu.show(ui.ctx(), &mut app);
        });
        assert!(text_rect(&out, "Start it", size).is_some());
        let cancel = text_rect(&out, "Never mind", size)
            .expect("confirmation inherited the menu's scroll offset")
            .center();
        let _ = ctx.run_ui(input(size, click(cancel)), |ui| {
            menu.show(ui.ctx(), &mut app);
        });
        assert!(menu.open && menu.pending.is_none());
        let out = settle(&ctx, size, |ui| {
            menu.show(ui.ctx(), &mut app);
        });
        assert!(
            text_rect(&out, "🌱 Start a new game", size).is_some(),
            "returning from confirmation lost the scroll position"
        );
        for pending in [
            Pending::Load(SaveSlot::Quick),
            Pending::Clear(SaveSlot::Quick),
            Pending::Overwrite(SaveSlot::Quick),
        ] {
            menu.pending = Some(pending);
            let out = settle(&ctx, size, |ui| {
                menu.show(ui.ctx(), &mut app);
            });
            let cancel = text_rect(&out, "Never mind", size).unwrap().center();
            let _ = ctx.run_ui(input(size, click(cancel)), |ui| {
                menu.show(ui.ctx(), &mut app);
            });
            assert!(menu.open && menu.pending.is_none());
        }
    }
}
