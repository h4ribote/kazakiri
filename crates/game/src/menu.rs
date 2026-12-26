//! List of the missions of all packs with their briefings, and the page with the mistakes in the packs.

use crate::hud::{AMBER, RED, WHITE};
use crate::options::STANDARD_PACK;
use crate::panels::{Act, Button, FAINT, Focus, PANEL, RAISED, button, text};
use crate::place::{Screen, Stage};
use crate::session::{Content, Notice};
use crate::settings::Settings;
use crate::words::Words;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use kazakiri_data::{Id, Library};
use std::collections::BTreeSet;

/// Rows of the list that are visible at once.
const ROWS: usize = 12;
/// Distance that a text moves with one key press or one step of the wheel.
const SCROLL_STEP: f32 = 40.0;

#[derive(Resource)]
pub struct Menu {
    /// Missions in the order of the list.
    pub missions: Vec<Id>,
    /// Those of them that can be started.
    pub playable: BTreeSet<Id>,
    /// Mistakes in the packs and the settings.
    problems: Vec<String>,
    /// Shows the mistakes instead of the missions.
    pub listing_problems: bool,
    pub chosen: usize,
    /// First visible row.
    first: usize,
}

impl Menu {
    pub fn new(library: &Library, language: &str, playable: BTreeSet<Id>, problems: Vec<String>) -> Menu {
        let mut missions: Vec<Id> = library.missions.keys().cloned().collect();
        missions.sort_by_key(|id| {
            let mission = &library.missions[id].value;
            (mission.order, mission.name.get(language).to_string(), id.clone())
        });
        let chosen = missions.iter().position(|id| playable.contains(id)).unwrap_or(0);
        Menu { missions, playable, problems, listing_problems: false, chosen, first: 0 }
    }

    /// The chosen mission, if it can be started.
    pub fn startable(&self) -> Option<&Id> {
        self.missions.get(self.chosen).filter(|id| self.playable.contains(*id))
    }
}

/// First row that keeps the chosen one visible.
fn scrolled(first: usize, chosen: usize) -> usize {
    first.clamp((chosen + 1).saturating_sub(ROWS), chosen)
}

/// Name of the pack of a mission, unless it is the standard one.
fn pack_of<'a>(library: &'a Library, id: &Id, language: &str) -> Option<&'a str> {
    let name = id.0.split(':').next().unwrap_or_default();
    (name != STANDARD_PACK).then(|| library.packs.get(name).map(|p| p.name.get(language))).flatten()
}

#[derive(Component)]
struct Page;

/// Text that is longer than its place.
#[derive(Component)]
struct Scroll;

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Menu), |mut menu: ResMut<Menu>, mut focus: ResMut<Focus>| {
            menu.set_changed();
            focus.0 = 0;
        });
        app.add_systems(Update, (browse, show.run_if(resource_changed::<Menu>)).chain().after(Stage::Display).run_if(in_state(Screen::Menu)));
    }
}

fn browse(keys: Res<ButtonInput<KeyCode>>, wheel: Res<AccumulatedMouseScroll>, mut menu: ResMut<Menu>, rows: Query<(&Button, &RelativeCursorPosition)>, mut texts: Query<(&mut ScrollPosition, &RelativeCursorPosition, &ComputedNode), With<Scroll>>) {
    let turn = if wheel.delta.y == 0.0 { 0.0 } else { wheel.delta.y.signum() };
    let steps = keys.just_pressed(KeyCode::ArrowDown) as i32 - keys.just_pressed(KeyCode::ArrowUp) as i32;
    let on_rows = rows.iter().any(|(b, cursor)| matches!(b.0, Act::Choose(_)) && cursor.cursor_over);
    let along_rows = if menu.listing_problems { 0 } else { steps - if on_rows { turn as i32 } else { 0 } };
    let chosen = menu.chosen.saturating_add_signed(along_rows as isize).min(menu.missions.len().saturating_sub(1));
    let first = scrolled(menu.first, chosen);
    if (chosen, first) != (menu.chosen, menu.first) {
        (menu.chosen, menu.first) = (chosen, first);
    }
    for (mut position, cursor, node) in &mut texts {
        let wanted = if cursor.cursor_over { -turn } else { 0.0 } + if menu.listing_problems { steps as f32 } else { 0.0 };
        if wanted != 0.0 {
            let hidden = (node.content_size.y - node.size.y).max(0.0) * node.inverse_scale_factor;
            position.0.y = (position.0.y + wanted * SCROLL_STEP).clamp(0.0, hidden);
        }
    }
}

/// Place for a text that may need more room than there is.
fn scroll() -> impl Bundle {
    (Scroll, RelativeCursorPosition::default(), Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), flex_direction: FlexDirection::Column, row_gap: px(12), overflow: Overflow::scroll_y(), ..default() })
}

fn show(mut commands: Commands, pages: Query<Entity, With<Page>>, menu: Res<Menu>, content: Res<Content>, words: Res<Words>, settings: Res<Settings>, notice: Res<Notice>) {
    pages.iter().for_each(|e| commands.entity(e).despawn());
    let title = if menu.listing_problems { words.problems } else { words.missions };
    let keys = if menu.listing_problems { words.problem_keys } else { words.menu_keys };
    commands
        .spawn((
            Page,
            DespawnOnExit(Screen::Menu),
            Node { width: percent(100), height: percent(100), flex_direction: FlexDirection::Column, padding: UiRect::axes(px(54), px(38)), row_gap: px(20), ..default() },
            BackgroundColor(Color::srgb(0.035, 0.055, 0.075)),
        ))
        .with_children(|c| {
            c.spawn((Node { align_items: AlignItems::Baseline, column_gap: px(22), ..default() }, children![text("KAZAKIRI", 44.0, WHITE), text(title, 18.0, AMBER)]));
            if menu.listing_problems {
                problems(c, &menu, &words);
            } else {
                missions(c, &menu, &content.library, &words, &settings.language, &notice.0);
            }
            c.spawn(text(keys, 14.0, FAINT));
        });
}

fn problems(c: &mut ChildSpawnerCommands, menu: &Menu, words: &Words) {
    c.spawn((Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), flex_direction: FlexDirection::Column, row_gap: px(18), padding: UiRect::all(px(28)), ..default() }, BackgroundColor(PANEL))).with_children(|c| {
        c.spawn(text(words.problem_note, 16.0, FAINT));
        c.spawn(scroll()).with_children(|c| {
            for problem in &menu.problems {
                c.spawn((text(problem.clone(), 15.0, WHITE), TextLayout::linebreak(LineBreak::WordOrCharacter), Node { flex_shrink: 0.0, ..default() }));
            }
        });
        c.spawn((Node::default(), children![button(words.back, Act::List, 0)]));
    });
}

fn missions(c: &mut ChildSpawnerCommands, menu: &Menu, library: &Library, words: &Words, language: &str, notice: &str) {
    c.spawn(Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), column_gap: px(26), ..default() }).with_children(|c| {
        c.spawn((Node { width: px(400), flex_shrink: 0.0, flex_direction: FlexDirection::Column, row_gap: px(4), padding: UiRect::all(px(10)), ..default() }, BackgroundColor(PANEL))).with_children(|c| {
            for (i, id) in menu.missions.iter().enumerate().skip(menu.first).take(ROWS) {
                let chosen = i == menu.chosen;
                c.spawn((
                    Button(Act::Choose(i)),
                    RelativeCursorPosition::default(),
                    Node { flex_direction: FlexDirection::Column, padding: UiRect::axes(px(14), px(9)), border: UiRect::left(px(3)), ..default() },
                    BackgroundColor(if chosen { RAISED } else { Color::NONE }),
                    BorderColor::all(if chosen { AMBER } else { Color::NONE }),
                ))
                .with_children(|c| {
                    c.spawn(text(library.missions[id].value.name.get(language), 19.0, if chosen { WHITE } else { FAINT }));
                    if let Some(pack) = pack_of(library, id, language) {
                        c.spawn(text(pack, 12.0, FAINT));
                    }
                    if !menu.playable.contains(id) {
                        c.spawn(text(words.unplayable, 12.0, RED));
                    }
                });
            }
            let hidden = menu.missions.len().saturating_sub(menu.first + ROWS);
            if hidden > 0 {
                c.spawn((text(format!("+{hidden}"), 14.0, FAINT), Node { margin: UiRect::left(px(17)), ..default() }));
            }
        });
        c.spawn((Node { flex_grow: 1.0, flex_basis: px(0), flex_direction: FlexDirection::Column, row_gap: px(14), padding: UiRect::all(px(28)), ..default() }, BackgroundColor(PANEL))).with_children(|c| {
            if let Some(id) = menu.missions.get(menu.chosen) {
                let mission = &library.missions[id].value;
                c.spawn(text(mission.name.get(language), 32.0, WHITE));
                let map = library.maps.get(&mission.map).map_or(mission.map.0.as_str(), |m| m.value.name.get(language));
                let pack = pack_of(library, id, language).map(|p| format!("     {}  {p}", words.pack)).unwrap_or_default();
                c.spawn(text(format!("{}  {map}{pack}", words.map), 15.0, FAINT));
                c.spawn(scroll()).with_child((text(mission.briefing.get(language).trim(), 18.0, WHITE), Node { max_width: px(820), flex_shrink: 0.0, ..default() }));
            }
            if !notice.is_empty() {
                c.spawn(text(notice, 15.0, RED));
            }
            c.spawn(Node { column_gap: px(16), ..default() }).with_children(|c| {
                // A mission that cannot be started has no button for it.
                let start = menu.startable().map(|_| (words.start.to_string(), Act::Start));
                let mistakes = (!menu.problems.is_empty()).then(|| (format!("{} {}", words.problems, menu.problems.len()), Act::Problems));
                for (turn, (label, act)) in start.into_iter().chain([(words.quit.to_string(), Act::Quit)]).chain(mistakes).enumerate() {
                    c.spawn(button(&label, act, turn));
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_row_stays_visible() {
        assert_eq!((scrolled(0, 3), scrolled(0, ROWS), scrolled(5, 2), scrolled(4, 9)), (0, 1, 2, 4));
    }

    /// Menu for the standard pack together with another one.
    fn menu(files: &[(&str, &str)]) -> (Library, Menu) {
        let folder = tempfile::tempdir().unwrap();
        let standard = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std");
        copy(&standard, &folder.path().join("std"));
        for (path, text) in files {
            let path = folder.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let content = kazakiri_check::load(folder.path());
        let menu = Menu::new(&content.library, "ja", content.playable, content.problems.iter().map(|p| p.to_string()).collect());
        (content.library, menu)
    }

    fn copy(from: &std::path::Path, to: &std::path::Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().map(|e| e.unwrap()) {
            let target = to.join(entry.file_name());
            if entry.path().is_dir() { copy(&entry.path(), &target) } else { _ = std::fs::copy(entry.path(), target).unwrap() }
        }
    }

    const PACK: (&str, &str) = ("extra/pack.toml", "name = { en = 'Extra', ja = '追加' }\nversion = '1'\nrequires = ['std']");

    #[test]
    fn missions_are_sorted_and_name_foreign_packs() {
        let (library, menu) = menu(&[PACK, ("extra/missions/early.toml", "extends = 'std:training'\nname = 'Early'\norder = -5")]);
        assert_eq!(menu.missions[0].0, "extra:early");
        assert!(menu.missions.len() > 1 && menu.missions.iter().all(|m| menu.playable.contains(m)));
        assert_eq!((pack_of(&library, &menu.missions[0], "ja"), pack_of(&library, &menu.missions[1], "ja")), (Some("追加"), None));
        assert!(menu.problems.is_empty() && menu.startable() == Some(&menu.missions[0]));
    }

    #[test]
    fn a_broken_mod_leaves_the_other_missions() {
        let broken = "extends = 'std:training'\nname = 'Broken'\norder = -5\nunits.viper.unit = 'extra:nothing'";
        let (_, mut menu) = menu(&[PACK, ("extra/missions/broken.toml", broken), ("extra/units/odd.toml", "name = 3")]);
        assert_eq!(menu.missions[0].0, "extra:broken");
        assert!(!menu.problems.is_empty() && menu.chosen > 0 && menu.startable().is_some(), "another mission is chosen at first");
        menu.chosen = 0;
        assert_eq!(menu.startable(), None);
    }
}
