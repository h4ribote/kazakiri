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
use bevy::ui::{RelativeCursorPosition, UiSystems};
use kazakiri_data::pack::PackInfo;
use kazakiri_data::{Id, Library};
use std::collections::BTreeSet;

/// Distance that a text moves with one key press or one step of the wheel.
const SCROLL_STEP: f32 = 40.0;

#[derive(Resource)]
pub struct Menu {
    /// Missions in the order of the list.
    pub missions: Vec<Id>,
    /// Those of them that can be started.
    pub playable: BTreeSet<Id>,
    /// Those of them that are still being checked.
    pub awaited: BTreeSet<Id>,
    /// Mistakes in the packs and the settings.
    pub problems: Vec<String>,
    /// Shows the mistakes instead of the missions.
    pub listing_problems: bool,
    pub chosen: usize,
}

impl Menu {
    /// Menu for all missions of a library before any of them is known to start. The awaited ones may turn out to.
    pub fn new(library: &Library, language: &str, awaited: BTreeSet<Id>, problems: Vec<String>) -> Menu {
        let mut missions: Vec<Id> = library.missions.keys().cloned().collect();
        missions.sort_by_key(|id| {
            let mission = &library.missions[id].value;
            (mission.order, mission.name.get(language).to_string(), id.clone())
        });
        let chosen = missions.iter().position(|id| awaited.contains(id)).unwrap_or(0);
        Menu { missions, playable: BTreeSet::new(), awaited, problems, listing_problems: false, chosen }
    }

    /// The chosen mission, if it can be started.
    pub fn startable(&self) -> Option<&Id> {
        self.missions.get(self.chosen).filter(|id| self.playable.contains(*id))
    }
}

/// How far the list of missions has been moved, which outlasts the page.
#[derive(Resource, Default)]
struct Offset {
    value: f32,
    /// The list moves until the chosen row is visible.
    follows: bool,
}

/// Distance by which a list must move to show all of a row. Both are given by their upper and lower ends.
fn missing((top, bottom): (f32, f32), (row_top, row_bottom): (f32, f32)) -> f32 {
    if row_top < top { row_top - top } else { (row_bottom - bottom).max(0.0) }
}

/// Pack of a mission, unless it is the standard one.
fn pack_of<'a>(library: &'a Library, id: &Id) -> Option<&'a PackInfo> {
    let name = id.0.split(':').next().unwrap_or_default();
    library.packs.get(name).filter(|_| name != STANDARD_PACK)
}

/// Name, version and author of a pack.
fn title_of(pack: &PackInfo, language: &str) -> String {
    let author = if pack.author.is_empty() { String::new() } else { format!(" ({})", pack.author) };
    format!("{} {}{author}", pack.name.get(language), pack.version)
}

/// Names and descriptions below a briefing, under the heading that they share.
#[derive(Debug, PartialEq)]
struct Notes {
    heading: &'static str,
    entries: Vec<[String; 2]>,
}

/// What a mission brings along: every kind of unit that the player can lead from the start, the map, and the pack unless it is the standard one.
fn notes(library: &Library, id: &Id, words: &Words, language: &str) -> Vec<Notes> {
    let mission = &library.missions[id].value;
    let first = mission.units.get_key_value(&mission.player);
    let mut kinds: Vec<&Id> = vec![];
    for (_, placement) in first.into_iter().chain(mission.units.iter().filter(|(_, p)| p.playable && !p.waits)) {
        if !kinds.contains(&&placement.unit) {
            kinds.push(&placement.unit);
        }
    }
    let units = kinds.into_iter().filter_map(|kind| library.units.get(kind)).map(|u| [u.value.name.get(language).to_string(), u.value.description.get(language).to_string()]);
    let map = library.maps.get(&mission.map).map(|m| [m.value.name.get(language).to_string(), m.value.description.get(language).to_string()]);
    let pack = pack_of(library, id).map(|p| [p.name.get(language).to_string(), p.description.get(language).to_string()]);
    let all = [(words.units, units.collect()), (words.map, Vec::from_iter(map)), (words.pack, Vec::from_iter(pack))];
    all.into_iter().filter(|(_, entries)| !entries.is_empty()).map(|(heading, entries)| Notes { heading, entries }).collect()
}

#[derive(Component)]
struct Page;

/// Text that is longer than its place.
#[derive(Component)]
struct Scroll;

/// The missions, whose rows also move.
#[derive(Component)]
struct List;

/// Mark that shows which part is visible of the list, or of the text about the chosen mission.
#[derive(Component)]
struct Bar {
    of_list: bool,
}

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Offset>();
        app.add_systems(OnEnter(Screen::Menu), |mut menu: ResMut<Menu>, mut focus: ResMut<Focus>| {
            menu.set_changed();
            focus.open(0);
        });
        app.add_systems(Update, (browse, show.run_if(resource_changed::<Menu>)).chain().after(Stage::Display).run_if(in_state(Screen::Menu)));
        app.add_systems(PostUpdate, follow.after(UiSystems::Layout).run_if(in_state(Screen::Menu)));
    }
}

fn browse(keys: Res<ButtonInput<KeyCode>>, wheel: Res<AccumulatedMouseScroll>, mut menu: ResMut<Menu>, mut offset: ResMut<Offset>, mut panes: Query<(&mut ScrollPosition, &RelativeCursorPosition, &ComputedNode, Has<List>), With<Scroll>>) {
    let turn = if wheel.delta.y == 0.0 { 0.0 } else { wheel.delta.y.signum() };
    let steps = keys.just_pressed(KeyCode::ArrowDown) as i32 - keys.just_pressed(KeyCode::ArrowUp) as i32;
    if !menu.listing_problems {
        let chosen = menu.chosen.saturating_add_signed(steps as isize).min(menu.missions.len().saturating_sub(1));
        if chosen != menu.chosen {
            menu.chosen = chosen;
        }
    }
    for (mut position, cursor, node, is_list) in &mut panes {
        let wanted = if cursor.cursor_over { -turn } else { 0.0 } + if menu.listing_problems { steps as f32 } else { 0.0 };
        if wanted != 0.0 {
            let hidden = (node.content_size.y - node.size.y).max(0.0) * node.inverse_scale_factor;
            position.0.y = (position.0.y + wanted * SCROLL_STEP).clamp(0.0, hidden);
            if is_list {
                *offset = Offset { value: position.0.y, follows: false };
            }
        }
    }
}

/// Moves the list to the chosen row after another one has been chosen, and the marks beside the list and the text.
fn follow(menu: Res<Menu>, mut offset: ResMut<Offset>, panes: Query<(&ComputedNode, &UiGlobalTransform, &mut ScrollPosition, Has<List>), With<Scroll>>, rows: Query<(&Button, &ComputedNode, &UiGlobalTransform), Without<Scroll>>, mut bars: Query<(&mut Node, &Bar)>) {
    let ends = |node: &ComputedNode, place: &UiGlobalTransform| (place.translation.y - node.size.y / 2.0, place.translation.y + node.size.y / 2.0);
    for (node, place, mut position, is_list) in panes {
        if node.size.y <= 0.0 {
            continue;
        }
        if offset.follows
            && is_list
            && let Some((_, row, at)) = rows.iter().find(|r| r.0.0 == Act::Choose(menu.chosen))
        {
            position.0.y = (position.0.y + missing(ends(node, place), ends(row, at)) * node.inverse_scale_factor).max(0.0);
            *offset = Offset { value: position.0.y, follows: false };
        }
        let whole = node.content_size.y.max(node.size.y) * node.inverse_scale_factor;
        let share = node.size.y * node.inverse_scale_factor / whole;
        for (mut bar, _) in bars.iter_mut().filter(|(_, bar)| bar.of_list == is_list) {
            let display = if share < 0.999 { Display::Flex } else { Display::None };
            bar.set_if_neq(Node { display, top: percent(position.0.y / whole * 100.0), height: percent(share * 100.0), ..bar_place() });
        }
    }
}

/// Way of a mark along the right edge of a box, with its distances from that edge and from the ends.
fn track(right: f32, end: f32) -> Node {
    Node { position_type: PositionType::Absolute, right: px(right), top: px(end), bottom: px(end), width: px(4), ..default() }
}

fn bar_place() -> Node {
    Node { position_type: PositionType::Absolute, width: percent(100), display: Display::None, ..default() }
}

/// Place for something that may need more room than there is, with the gap between its parts.
fn scroll(gap: f32) -> impl Bundle {
    (Scroll, RelativeCursorPosition::default(), Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), flex_direction: FlexDirection::Column, row_gap: px(gap), overflow: Overflow::scroll_y(), ..default() })
}

fn show(mut commands: Commands, pages: Query<Entity, With<Page>>, menu: Res<Menu>, mut offset: ResMut<Offset>, content: Res<Content>, words: Res<Words>, settings: Res<Settings>, notice: Res<Notice>) {
    pages.iter().for_each(|e| commands.entity(e).despawn());
    offset.follows = true;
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
                missions(c, &menu, offset.value, &content.library, &words, &settings.language, &notice.0);
            }
            c.spawn(text(keys, 14.0, FAINT));
        });
}

fn problems(c: &mut ChildSpawnerCommands, menu: &Menu, words: &Words) {
    c.spawn((Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), flex_direction: FlexDirection::Column, row_gap: px(18), padding: UiRect::all(px(28)), ..default() }, BackgroundColor(PANEL))).with_children(|c| {
        c.spawn(text(words.problem_note, 16.0, FAINT));
        c.spawn(scroll(12.0)).with_children(|c| {
            for problem in &menu.problems {
                c.spawn((text(problem.clone(), 15.0, WHITE), TextLayout::linebreak(LineBreak::WordOrCharacter), Node { flex_shrink: 0.0, ..default() }));
            }
        });
        c.spawn((Node::default(), children![button(words.back, Act::List, 0, true)]));
    });
}

/// Row of the list.
fn row(c: &mut ChildSpawnerCommands, menu: &Menu, i: usize, library: &Library, words: &Words, language: &str) {
    let (id, chosen) = (&menu.missions[i], i == menu.chosen);
    c.spawn((
        Button(Act::Choose(i)),
        RelativeCursorPosition::default(),
        Node { flex_shrink: 0.0, flex_direction: FlexDirection::Column, padding: UiRect::axes(px(14), px(9)), border: UiRect::left(px(3)), ..default() },
        BackgroundColor(if chosen { RAISED } else { Color::NONE }),
        BorderColor::all(if chosen { AMBER } else { Color::NONE }),
    ))
    .with_children(|c| {
        c.spawn(text(library.missions[id].value.name.get(language), 19.0, if chosen { WHITE } else { FAINT }));
        if let Some(pack) = pack_of(library, id) {
            c.spawn(text(pack.name.get(language), 12.0, FAINT));
        }
        if menu.awaited.contains(id) {
            c.spawn(text(words.awaited, 12.0, FAINT));
        } else if !menu.playable.contains(id) {
            c.spawn(text(words.unplayable, 12.0, RED));
        }
    });
}

fn missions(c: &mut ChildSpawnerCommands, menu: &Menu, offset: f32, library: &Library, words: &Words, language: &str, notice: &str) {
    c.spawn(Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), column_gap: px(26), ..default() }).with_children(|c| {
        c.spawn((Node { width: px(400), flex_shrink: 0.0, flex_direction: FlexDirection::Column, padding: UiRect::new(px(10), px(16), px(10), px(10)), ..default() }, BackgroundColor(PANEL))).with_children(|c| {
            c.spawn((List, scroll(4.0), ScrollPosition(Vec2::new(0.0, offset)))).with_children(|c| (0..menu.missions.len()).for_each(|i| row(c, menu, i, library, words, language)));
            c.spawn(track(6.0, 10.0)).with_child((Bar { of_list: true }, bar_place(), BackgroundColor(FAINT.with_alpha(0.5))));
        });
        c.spawn((Node { flex_grow: 1.0, flex_basis: px(0), flex_direction: FlexDirection::Column, row_gap: px(14), padding: UiRect::all(px(28)), ..default() }, BackgroundColor(PANEL))).with_children(|c| {
            if let Some(id) = menu.missions.get(menu.chosen) {
                let mission = &library.missions[id].value;
                c.spawn(text(mission.name.get(language), 32.0, WHITE));
                let map = library.maps.get(&mission.map).map_or(mission.map.0.as_str(), |m| m.value.name.get(language));
                let pack = pack_of(library, id).map(|p| format!("     {}  {}", words.pack, title_of(p, language))).unwrap_or_default();
                c.spawn(text(format!("{}  {map}{pack}", words.map), 15.0, FAINT));
                let line = |content: String, size: f32, color: Color| (text(content, size, color), Node { max_width: px(820), flex_shrink: 0.0, ..default() });
                c.spawn(Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), flex_direction: FlexDirection::Column, ..default() }).with_children(|c| {
                    c.spawn(scroll(6.0)).with_children(|c| {
                        c.spawn(line(mission.briefing.get(language).trim().into(), 18.0, WHITE));
                        for notes in notes(library, id, words, language) {
                            c.spawn((text(notes.heading, 14.0, AMBER), Node { margin: UiRect::top(px(16)), flex_shrink: 0.0, ..default() }));
                            for [name, description] in notes.entries {
                                c.spawn(line(name, 16.0, WHITE));
                                if !description.is_empty() {
                                    c.spawn(line(description, 15.0, FAINT));
                                }
                            }
                        }
                    });
                    c.spawn(track(-18.0, 0.0)).with_child((Bar { of_list: false }, bar_place(), BackgroundColor(FAINT.with_alpha(0.5))));
                });
            }
            if !notice.is_empty() {
                c.spawn(text(notice, 15.0, RED));
            }
            // The button to start keeps its place, so that no other one gets the key meant for it.
            let startable = menu.startable().is_some();
            if menu.missions.get(menu.chosen).is_some_and(|id| menu.awaited.contains(id)) {
                c.spawn(text(words.awaited_note, 15.0, FAINT));
            } else if !startable {
                c.spawn(text(words.unplayable_note, 15.0, RED));
            }
            c.spawn(Node { column_gap: px(16), ..default() }).with_children(|c| {
                let mistakes = (!menu.problems.is_empty()).then(|| (format!("{} {}", words.problems, menu.problems.len()), Act::Problems, true));
                for (turn, (label, act, usable)) in [(words.start.to_string(), Act::Start, startable), (words.quit.to_string(), Act::Quit, true)].into_iter().chain(mistakes).enumerate() {
                    c.spawn(button(&label, act, turn, usable));
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn lists_move_only_as_far_as_needed() {
        let list = (100.0, 500.0);
        assert_eq!([(100.0, 140.0), (460.0, 500.0), (480.0, 520.0), (60.0, 100.0)].map(|row| missing(list, row)), [0.0, 0.0, 20.0, -40.0]);
    }

    /// Menu for the standard pack together with another one after all checks.
    fn menu(files: &[(&str, &str)]) -> (Arc<Library>, Menu) {
        let folder = crate::tests::packs(files);
        let (content, menu, _) = crate::open(crate::tests::ready::definitions(folder.path()), folder.path().into(), "ja", None, None, |_| false);
        (content.library, menu)
    }

    #[test]
    fn missions_are_sorted_and_name_foreign_packs() {
        let (library, menu) = menu(&[("missions/early.toml", "extends = 'std:training'\nname = 'Early'\norder = -5")]);
        assert_eq!(menu.missions[0].0, "extra:early");
        assert!(menu.missions.len() > 1 && menu.missions.iter().all(|m| menu.playable.contains(m)));
        assert_eq!([0, 1].map(|i| pack_of(&library, &menu.missions[i]).map(|p| title_of(p, "ja"))), [Some("追加 1".into()), None]);
        assert_eq!(title_of(&PackInfo { author: "Somebody".into(), ..library.packs["extra"].clone() }, "en"), "Extra 1 (Somebody)");
        assert!(menu.problems.is_empty() && menu.startable() == Some(&menu.missions[0]));
    }

    #[test]
    fn briefings_describe_units_map_and_pack() {
        let folder = crate::tests::packs(&[("missions/early.toml", "extends = 'std:practice'\nname = 'Early'")]);
        let (library, _) = Library::read(folder.path());
        let words = Words::of("en");
        let all = notes(&library, &"extra:early".into(), &words, "en");
        assert_eq!(all.iter().map(|n| n.heading).collect::<Vec<_>>(), [words.units, words.map, words.pack]);
        let mission = &library.missions[&"extra:early".into()].value;
        let units = &all[0].entries;
        assert_eq!(units[0][0], library.units[&mission.units[&mission.player].unit].value.name.get("en"));
        assert!(units.len() > 5 && units.iter().enumerate().all(|(i, u)| !u[1].is_empty() && !units[..i].contains(u)), "every kind is described once: {units:#?}");
        assert_eq!(notes(&library, &"std:practice".into(), &words, "en").len(), 2, "the standard pack needs no introduction");
    }

    #[test]
    fn everything_that_a_mission_offers_is_described() {
        let library = kazakiri_testing::library();
        for language in ["ja", "en"] {
            let bare = library.missions.keys().flat_map(|id| notes(&library, id, &Words::of(language), language)).flat_map(|n| n.entries).filter(|[_, description]| description.is_empty()).map(|[name, _]| name);
            assert_eq!(bare.collect::<BTreeSet<_>>(), BTreeSet::new());
        }
    }

    #[test]
    fn a_broken_mod_leaves_the_other_missions() {
        let broken = "extends = 'std:training'\nname = 'Broken'\norder = -5\nunits.viper.unit = 'extra:nothing'";
        let (_, mut menu) = menu(&[("missions/broken.toml", broken), ("units/odd.toml", "name = 3")]);
        assert_eq!(menu.missions[0].0, "extra:broken");
        assert!(!menu.problems.is_empty() && menu.chosen > 0 && menu.startable().is_some(), "another mission is chosen at first");
        menu.chosen = 0;
        assert_eq!(menu.startable(), None);
    }
}
