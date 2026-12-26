//! Buttons that work with mouse and keyboard, and the panels over a mission: loading, pause and result.

use crate::canvas::SHADOW;
use crate::hud::{AMBER, GREEN, RED, WHITE};
use crate::menu::Menu;
use crate::models::Wardrobe;
use crate::place::{Phase, Screen, Stage};
use crate::scenery::Pending;
use crate::session::{Chosen, Content, Scripted, Session, Tick};
use crate::settings::Settings;
use crate::words::{Words, duration};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use kazakiri_sim::event::Status;

pub const PANEL: Color = Color::srgba(0.055, 0.085, 0.11, 0.94);
pub const RAISED: Color = Color::srgb(0.10, 0.15, 0.19);
pub const FAINT: Color = Color::srgb(0.56, 0.65, 0.70);

/// What a button does.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// Selects a mission of the list.
    Choose(usize),
    Start,
    Quit,
    Resume,
    Restart,
    /// Goes to the list of missions.
    List,
    /// Goes to the list of mistakes in the packs.
    Problems,
}

#[derive(Component)]
pub struct Button(pub Act);

/// Place of a button among those that the keyboard reaches.
#[derive(Component)]
pub struct Turn(pub usize);

/// Button that the enter key presses.
#[derive(Resource, Default)]
pub struct Focus(pub usize);

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Act>()
            .init_resource::<Focus>()
            .init_resource::<Ending>()
            .add_systems(Update, (press, paint, perform).chain().before(Stage::Input))
            .add_systems(OnEnter(Screen::Mission), |mut ending: ResMut<Ending>| *ending = Ending::default())
            .add_systems(OnEnter(Phase::Loading), veil)
            .add_systems(Update, wait.after(Stage::Display).run_if(in_state(Phase::Loading)))
            .add_systems(OnEnter(Phase::Paused), pause)
            .add_systems(Update, (|mut acts: MessageWriter<Act>| _ = acts.write(Act::Resume)).before(perform).run_if(in_state(Phase::Paused).and_then(bevy::input::common_conditions::input_just_pressed(KeyCode::Escape))))
            .add_systems(Update, (|mut acts: MessageWriter<Act>| _ = acts.write(Act::List)).before(perform).run_if((|menu: Res<Menu>| menu.listing_problems).and_then(in_state(Screen::Menu)).and_then(bevy::input::common_conditions::input_just_pressed(KeyCode::Escape))))
            .add_systems(OnEnter(Phase::Result), result.run_if(resource_exists::<Session>))
            .add_systems(Tick, finish.run_if(not(resource_exists::<Scripted>)));
    }
}

pub fn text(content: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (Text::new(content), TextFont::from_font_size(FontSize::Px(size)), TextColor(color))
}

pub fn button(label: &str, act: Act, turn: usize) -> impl Bundle {
    (
        Button(act),
        Turn(turn),
        RelativeCursorPosition::default(),
        Node { min_width: px(210), padding: UiRect::axes(px(22), px(11)), border: UiRect::all(px(1)), justify_content: JustifyContent::Center, ..default() },
        BackgroundColor(RAISED),
        BorderColor::all(FAINT.with_alpha(0.4)),
        children![text(label, 18.0, WHITE)],
    )
}

/// Index of the button after a number of steps, which wraps around.
fn moved(focus: usize, steps: i32, count: usize) -> usize {
    if count == 0 { 0 } else { (focus as i32 + steps).rem_euclid(count as i32) as usize }
}

fn press(keys: Res<ButtonInput<KeyCode>>, mouse: Res<ButtonInput<MouseButton>>, mut pointer: MessageReader<CursorMoved>, screen: Res<State<Screen>>, mut focus: ResMut<Focus>, buttons: Query<(&Button, Option<&Turn>, &RelativeCursorPosition)>, mut acts: MessageWriter<Act>) {
    let pointed = pointer.read().count() > 0;
    let pressed = |k: &[KeyCode]| k.iter().any(|k| keys.just_pressed(*k)) as i32;
    let mut steps = pressed(&[KeyCode::ArrowRight]) - pressed(&[KeyCode::ArrowLeft]);
    // In the menu these keys move through the list.
    if *screen.get() == Screen::Mission {
        steps += pressed(&[KeyCode::ArrowDown]) - pressed(&[KeyCode::ArrowUp]);
    }
    let count = buttons.iter().filter(|b| b.1.is_some()).count();
    if steps != 0 {
        focus.0 = moved(focus.0, steps, count);
    }
    for (button, turn, cursor) in &buttons {
        if !cursor.cursor_over {
            continue;
        }
        if let Some(turn) = turn.filter(|_| pointed) {
            focus.0 = turn.0;
        }
        if mouse.just_pressed(MouseButton::Left) {
            acts.write(button.0);
        }
    }
    if pressed(&[KeyCode::Enter, KeyCode::NumpadEnter]) > 0
        && let Some((button, ..)) = buttons.iter().find(|b| b.1.is_some_and(|t| t.0 == focus.0))
    {
        acts.write(button.0);
    }
}

fn paint(focus: Res<Focus>, mut buttons: Query<(&Turn, &mut BackgroundColor, &mut BorderColor)>) {
    for (turn, mut back, mut border) in &mut buttons {
        let focused = turn.0 == focus.0;
        back.set_if_neq(BackgroundColor(if focused { Color::srgb(0.17, 0.24, 0.29) } else { RAISED }));
        border.set_if_neq(BorderColor::all(if focused { AMBER } else { FAINT.with_alpha(0.4) }));
    }
}

fn perform(mut acts: MessageReader<Act>, mut screen: ResMut<NextState<Screen>>, phase: Option<ResMut<NextState<Phase>>>, mut menu: ResMut<Menu>, mut chosen: ResMut<Chosen>, mut exit: MessageWriter<AppExit>) {
    // Of several presses in one frame only the last one counts.
    let Some(act) = acts.read().last() else { return };
    match act {
        Act::Choose(i) => menu.chosen = *i,
        Act::Start => {
            if let Some(id) = menu.startable() {
                chosen.0 = id.clone();
                screen.set(Screen::Mission);
            }
        }
        Act::Quit => _ = exit.write(AppExit::Success),
        Act::Problems => menu.listing_problems = true,
        Act::List => {
            menu.listing_problems = false;
            screen.set(Screen::Menu);
        }
        Act::Restart => {
            screen.set(Screen::Mission);
            phase.into_iter().for_each(|mut p| p.set(Phase::Loading));
        }
        Act::Resume => phase.into_iter().for_each(|mut p| p.set(Phase::Running)),
    }
}

/// Darkens the whole picture and holds a box in its middle.
fn cover(color: Color) -> impl Bundle {
    (Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }, BackgroundColor(color), GlobalZIndex(10))
}

fn veil(mut commands: Commands, words: Res<Words>, content: Res<Content>, chosen: Res<Chosen>, settings: Res<Settings>) {
    let name = content.library.missions.get(&chosen.0).map_or("", |m| m.value.name.get(&settings.language));
    commands.spawn((
        cover(Color::srgb(0.04, 0.06, 0.08)),
        DespawnOnExit(Phase::Loading),
        children![(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: px(14), ..default() }, children![text(name, 30.0, WHITE), text(words.loading, 16.0, FAINT)])],
    ));
}

/// Frames between the arrival of everything and the start, in which the renderer prepares what the veil hides.
const REHEARSAL: u32 = 20;

fn wait(mut calm: Local<u32>, assets: Res<AssetServer>, wardrobe: Res<Wardrobe>, pending: Res<Pending>, mut phase: ResMut<NextState<Phase>>) {
    *calm = if wardrobe.complete(&assets) && pending.0 == 0 { *calm + 1 } else { 0 };
    if *calm > REHEARSAL {
        *calm = 0;
        phase.set(Phase::Running);
    }
}

fn boxed() -> impl Bundle {
    (Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(34)), row_gap: px(12), min_width: px(430), max_width: px(760), border: UiRect::top(px(3)), ..default() }, BackgroundColor(PANEL), BorderColor::all(AMBER))
}

fn pause(mut commands: Commands, words: Res<Words>, mut focus: ResMut<Focus>) {
    focus.0 = 0;
    commands.spawn((cover(Color::srgba(0.0, 0.02, 0.04, 0.45)), DespawnOnExit(Phase::Paused))).with_children(|c| {
        c.spawn(boxed()).with_children(|c| {
            c.spawn((text(words.paused, 28.0, WHITE), Node { margin: UiRect::bottom(px(10)), ..default() }));
            for (i, (label, act)) in [(words.resume, Act::Resume), (words.restart, Act::Restart), (words.to_list, Act::List)].into_iter().enumerate() {
                c.spawn(button(label, act, i));
            }
            c.spawn(text(words.panel_keys, 13.0, FAINT));
        });
    });
}

/// Follows how the mission ends.
#[derive(Resource, Default)]
struct Ending {
    /// Whether the mission is decided and whether the player's unit is lost.
    state: (bool, bool),
    since: f64,
    shown: bool,
}

/// Time between the end and its panel, in which the player sees what happened.
const LAST_LOOK: f64 = 5.0;

impl Ending {
    /// Takes note of the state at a time and tells whether the panel is due. Every change of the state is shown once.
    fn due(&mut self, state: (bool, bool), now: f64) -> bool {
        if state != self.state {
            *self = Ending { state, since: now, shown: false };
        }
        let due = state != (false, false) && !self.shown && now - self.since > LAST_LOOK;
        self.shown |= due;
        due
    }
}

fn finish(session: Res<Session>, mut ending: ResMut<Ending>, mut phase: ResMut<NextState<Phase>>) {
    let lost = !session.player().is_some_and(|u| u.alive());
    if ending.due((session.world.mission().outcome.is_some(), lost), session.time()) {
        phase.set(Phase::Result);
    }
}

fn result(mut commands: Commands, session: Res<Session>, words: Res<Words>, settings: Res<Settings>, mut focus: ResMut<Focus>) {
    let progress = session.world.mission();
    let success = progress.outcome.unwrap_or(false);
    let alive = session.player().is_some_and(|u| u.alive());
    // A lost aircraft leaves nothing but a new attempt.
    focus.0 = if success { 1 } else { 0 };
    commands.spawn((cover(Color::srgba(0.0, 0.02, 0.04, 0.55)), DespawnOnExit(Phase::Result))).with_children(|c| {
        c.spawn(boxed()).with_children(|c| {
            c.spawn((text(if success { words.success } else { words.failure }, 34.0, if success { GREEN } else { RED }), TextShadow { offset: Vec2::splat(1.5), color: SHADOW }));
            c.spawn(text(format!("{}  {}", words.duration, duration(session.time())), 16.0, FAINT));
            c.spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(7), margin: UiRect::vertical(px(12)), ..default() }).with_children(|c| {
                for (o, status) in progress.mission.objectives.values().zip(&progress.objectives).filter(|(_, s)| **s != Status::Hidden) {
                    let color = match status {
                        Status::Complete => GREEN,
                        Status::Failed => RED,
                        _ => FAINT,
                    };
                    let note = if o.required { String::new() } else { format!(" ({})", words.optional) };
                    c.spawn((Node { column_gap: px(14), ..default() }, children![(text(words.status(*status), 17.0, color), Node { width: px(78), flex_shrink: 0.0, ..default() }), text(format!("{}{note}", o.text.get(&settings.language)), 17.0, WHITE)]));
                }
            });
            let mut acts = vec![(words.retry, Act::Restart), (words.to_list, Act::List)];
            if alive {
                acts.push((words.fly_on, Act::Resume));
            }
            for (i, (label, act)) in acts.into_iter().enumerate() {
                c.spawn(button(label, act, i));
            }
            c.spawn(text(words.panel_keys, 13.0, FAINT));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_wraps_around() {
        assert_eq!((moved(0, -1, 3), moved(2, 1, 3), moved(1, 0, 3), moved(0, 1, 0)), (2, 0, 1, 0));
    }

    #[test]
    fn every_ending_is_shown_once() {
        let mut ending = Ending::default();
        assert!(!ending.due((false, false), 100.0));
        assert!(!ending.due((true, false), 101.0) && !ending.due((true, false), 105.0));
        assert!(ending.due((true, false), 106.5));
        // The player flies on and crashes later.
        assert!(!ending.due((true, false), 300.0) && !ending.due((true, true), 301.0));
        assert!(ending.due((true, true), 306.5) && !ending.due((true, true), 400.0));
    }
}
