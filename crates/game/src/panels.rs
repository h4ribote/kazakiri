//! Buttons that work with mouse and keyboard, and the panels over a mission: loading, pause and result.

use crate::canvas::{Canvas, HINTING, LINE, SHADOW, rows, wrap};
use crate::hud::{AMBER, GREEN, RED, Radio, Said, WHITE};
use crate::menu::Menu;
use crate::models::Wardrobe;
use crate::place::{Phase, Screen, Stage};
use crate::scenery::Pending;
use crate::session::{Chosen, Content, Scripted, Session, Tick};
use crate::settings::Settings;
use crate::words::{Words, duration};
use bevy::input::common_conditions::input_just_pressed;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use bevy::window::WindowFocused;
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

/// Button that the enter key presses, and whether the mouse may press one.
#[derive(Resource, Default)]
pub struct Focus {
    turn: usize,
    guard: Option<Guard>,
}

/// Protects a page that has just opened from a click that was meant for something else.
struct Guard {
    /// Remaining time in seconds.
    rest: f32,
    /// Pointer when it was seen first.
    from: Option<Vec2>,
    /// The pointer must move before a click counts.
    still: bool,
}

/// Shortest time between the opening of a panel or the return to the window and a click that counts.
const REFLEX: f32 = 0.4;
/// Distance over which the pointer has moved on purpose.
const ON_PURPOSE: f32 = 12.0;

impl Focus {
    /// Starts on a button of a page that the player has opened.
    pub fn open(&mut self, turn: usize) {
        *self = Focus { turn, guard: None };
    }

    /// Starts on a button of a panel that appears during the mission.
    fn interrupt(&mut self, turn: usize) {
        *self = Focus { turn, guard: Some(Guard { rest: REFLEX, from: None, still: true }) };
    }

    /// Takes the click with which the player returns to the window for nothing else.
    fn come_back(&mut self) {
        let still = self.guard.as_ref().is_some_and(|g| g.still);
        self.guard = Some(Guard { rest: REFLEX, from: None, still });
    }

    fn watch(&mut self, pointer: Option<Vec2>, seconds: f32) {
        let Some(guard) = &mut self.guard else { return };
        guard.rest -= seconds;
        guard.from = guard.from.or(pointer);
        if let (Some(from), Some(now)) = (guard.from, pointer) {
            guard.still &= from.distance(now) < ON_PURPOSE;
        }
        if guard.rest <= 0.0 && !guard.still {
            self.guard = None;
        }
    }

    /// Whether a click on a button counts. Continuing the mission does no harm at any time.
    fn admits(&self, act: Act) -> bool {
        act == Act::Resume || self.guard.is_none()
    }
}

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
            .add_systems(Update, recall.after(Stage::Display).run_if(in_state(Phase::Paused)))
            .add_systems(Update, escape.before(perform).run_if(input_just_pressed(KeyCode::Escape)))
            .add_systems(OnEnter(Phase::Result), result.run_if(resource_exists::<Session>))
            .add_systems(Tick, finish.run_if(not(resource_exists::<Scripted>)));
    }
}

pub fn text(content: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (Text::new(content), TextFont::from_font_size(FontSize::Px(size)), TextColor(color), HINTING)
}

/// Button with a text. One that cannot do anything now is fainter.
pub fn button(label: &str, act: Act, turn: usize, usable: bool) -> impl Bundle {
    (
        Button(act),
        Turn(turn),
        RelativeCursorPosition::default(),
        Node { min_width: px(210), padding: UiRect::axes(px(22), px(11)), border: UiRect::all(px(1)), justify_content: JustifyContent::Center, ..default() },
        BackgroundColor(RAISED),
        BorderColor::all(FAINT.with_alpha(0.4)),
        children![text(label, 18.0, if usable { WHITE } else { FAINT.with_alpha(0.55) })],
    )
}

/// Leaves the page that is open. In the running mission the key opens the pause.
fn escape(phase: Option<Res<State<Phase>>>, menu: Res<Menu>, mut acts: MessageWriter<Act>) {
    match phase.map(|p| *p.get()) {
        Some(Phase::Paused) => _ = acts.write(Act::Resume),
        Some(Phase::Loading) => _ = acts.write(Act::List),
        None if menu.listing_problems => _ = acts.write(Act::List),
        _ => {}
    }
}

/// Index of the button after a number of steps, which wraps around.
fn moved(focus: usize, steps: i32, count: usize) -> usize {
    if count == 0 { 0 } else { (focus as i32 + steps).rem_euclid(count as i32) as usize }
}

fn press(
    (keys, mouse, time): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>, Res<Time<Real>>), (mut pointer, mut returns): (MessageReader<CursorMoved>, MessageReader<WindowFocused>), screen: Res<State<Screen>>, mut focus: ResMut<Focus>,
    buttons: Query<(&Button, Option<&Turn>, &RelativeCursorPosition)>, mut acts: MessageWriter<Act>,
) {
    let place = pointer.read().last().map(|m| m.position);
    let pointed = place.is_some();
    if returns.read().any(|w| w.focused) {
        focus.come_back();
    }
    focus.watch(place, time.delta_secs());
    let pressed = |k: &[KeyCode]| k.iter().any(|k| keys.just_pressed(*k)) as i32;
    let mut steps = pressed(&[KeyCode::ArrowRight]) - pressed(&[KeyCode::ArrowLeft]);
    // In the menu these keys move through the list.
    if *screen.get() == Screen::Mission {
        steps += pressed(&[KeyCode::ArrowDown]) - pressed(&[KeyCode::ArrowUp]);
    }
    let count = buttons.iter().filter(|b| b.1.is_some()).count();
    if steps != 0 {
        focus.turn = moved(focus.turn, steps, count);
    }
    for (button, turn, cursor) in &buttons {
        if !cursor.cursor_over {
            continue;
        }
        if let Some(turn) = turn.filter(|_| pointed) {
            focus.turn = turn.0;
        }
        if mouse.just_pressed(MouseButton::Left) && focus.admits(button.0) {
            acts.write(button.0);
        }
    }
    if pressed(&[KeyCode::Enter, KeyCode::NumpadEnter]) > 0
        && let Some((button, ..)) = buttons.iter().find(|b| b.1.is_some_and(|t| t.0 == focus.turn))
    {
        acts.write(button.0);
    }
}

fn paint(focus: Res<Focus>, mut buttons: Query<(&Turn, &mut BackgroundColor, &mut BorderColor)>) {
    for (turn, mut back, mut border) in &mut buttons {
        let focused = turn.0 == focus.turn;
        back.set_if_neq(BackgroundColor(if focused { Color::srgb(0.17, 0.24, 0.29) } else { RAISED }));
        border.set_if_neq(BorderColor::all(if focused { AMBER } else { FAINT.with_alpha(0.4) }));
    }
}

fn perform(mut acts: MessageReader<Act>, mut screen: ResMut<NextState<Screen>>, phase: Option<ResMut<NextState<Phase>>>, mut menu: ResMut<Menu>, mut focus: ResMut<Focus>, mut chosen: ResMut<Chosen>, mut exit: MessageWriter<AppExit>) {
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
        Act::Problems => {
            menu.listing_problems = true;
            focus.open(0);
        }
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
        children![(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: px(14), ..default() }, children![text(name, 30.0, WHITE), text(words.loading, 16.0, FAINT), text(words.loading_keys, 13.0, FAINT)])],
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

/// Least width of a box with buttons.
const BOX: f32 = 430.0;

fn boxed() -> impl Bundle {
    (Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(34)), row_gap: px(12), min_width: px(BOX), max_width: px(760), border: UiRect::top(px(3)), ..default() }, BackgroundColor(PANEL), BorderColor::all(AMBER))
}

/// Opens the panel of the pause. It lies low enough for the first button to be in the middle of the window, where the pointer is released.
fn pause(mut commands: Commands, words: Res<Words>, mut focus: ResMut<Focus>) {
    focus.interrupt(0);
    commands.spawn((cover(Color::srgba(0.0, 0.02, 0.04, 0.45)), DespawnOnExit(Phase::Paused))).with_children(|c| {
        c.spawn((boxed(), UiTransform::from_translation(Val2::px(0.0, 38.0)))).with_children(|c| {
            c.spawn((text(words.paused, 28.0, WHITE), Node { margin: UiRect::bottom(px(10)), ..default() }));
            for (i, (label, act)) in [(words.resume, Act::Resume), (words.restart, Act::Restart), (words.to_list, Act::List)].into_iter().enumerate() {
                c.spawn(button(label, act, i, true));
            }
            c.spawn(text(words.panel_keys, 13.0, FAINT));
        });
    });
}

/// Panel with the last messages, and the size of the interface for which it was made.
#[derive(Component)]
pub struct Log(Vec2);

/// Space around that panel, and between its edge and its texts.
const MARGIN: f32 = 14.0;
const INSET: f32 = 16.0;
/// Size of the letters of its heading, of a sender and of a message, and the space above each message.
const HEADING: f32 = 16.0;
const SENDER: f32 = 13.0;
const MESSAGE: f32 = 16.0;
const APART: f32 = 9.0;

/// Room for the texts of the panel in an interface of a size, to the left of the box with the buttons and below the heading.
fn log_room(size: Vec2) -> Vec2 {
    Vec2::new((size.x - BOX) / 2.0, size.y) - 2.0 * (MARGIN + INSET) - Vec2::Y * HEADING * LINE
}

/// The newest messages that fit into a room, divided into lines, with the oldest first.
fn recalled(said: &[Said], room: Vec2) -> Vec<Said> {
    let mut left = room.y;
    let height = |text: &str, size: f32| if text.is_empty() { 0.0 } else { rows(text) * size * LINE };
    let broken = said.iter().rev().map(|s| Said { from: wrap(&s.from, SENDER, room.x), text: wrap(&s.text, MESSAGE, room.x) });
    let mut shown: Vec<Said> = broken
        .take_while(|s| {
            left -= APART + height(&s.from, SENDER) + height(&s.text, MESSAGE);
            left >= 0.0
        })
        .collect();
    shown.reverse();
    shown
}

/// Shows the last messages beside the pause, and again after the window has changed its size.
fn recall(mut commands: Commands, canvas: Res<Canvas>, radio: Res<Radio>, words: Res<Words>, logs: Query<(Entity, &Log)>) {
    if radio.said.is_empty() || logs.iter().any(|(_, log)| log.0 == canvas.size) {
        return;
    }
    logs.iter().for_each(|(log, _)| commands.entity(log).despawn());
    let room = log_room(canvas.size);
    let line = |content: String, size: f32, color: Color| (text(content, size, color), TextLayout::default().with_no_wrap());
    let column = Node { position_type: PositionType::Absolute, left: px(MARGIN), height: percent(100), flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, ..default() };
    commands.spawn((Log(canvas.size), column, GlobalZIndex(11), DespawnOnExit(Phase::Paused))).with_children(|c| {
        c.spawn((Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(INSET)), width: px(room.x + 2.0 * INSET), ..default() }, BackgroundColor(PANEL.with_alpha(0.99)))).with_children(|c| {
            c.spawn(line(words.last_messages.into(), HEADING, FAINT));
            for s in recalled(&radio.said, room) {
                c.spawn(Node { flex_direction: FlexDirection::Column, margin: UiRect::top(px(APART)), ..default() }).with_children(|c| {
                    if !s.from.is_empty() {
                        c.spawn(line(s.from, SENDER, AMBER));
                    }
                    c.spawn(line(s.text, MESSAGE, WHITE));
                });
            }
        });
    });
}

/// Follows how the mission ends.
#[derive(Resource, Default)]
struct Ending {
    /// Whether the mission is decided, and whether no unit is left that the player controls or may take over.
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
    if ending.due((session.world.mission().outcome.is_some(), session.world.seats().is_empty()), session.time()) {
        phase.set(Phase::Result);
    }
}

/// Heading of the result. A mission that is not decided ends here only because no unit is left.
fn verdict(outcome: Option<bool>, words: &Words) -> (&'static str, Color) {
    match outcome {
        Some(true) => (words.success, GREEN),
        Some(false) => (words.failure, RED),
        None => (words.no_unit_left, AMBER),
    }
}

fn result(mut commands: Commands, session: Res<Session>, words: Res<Words>, settings: Res<Settings>, mut focus: ResMut<Focus>) {
    let progress = session.world.mission();
    let (heading, color) = verdict(progress.outcome, &words);
    focus.interrupt(if progress.outcome == Some(true) { 1 } else { 0 });
    commands.spawn((cover(Color::srgba(0.0, 0.02, 0.04, 0.55)), DespawnOnExit(Phase::Result))).with_children(|c| {
        c.spawn(boxed()).with_children(|c| {
            c.spawn((text(heading, 34.0, color), TextShadow { offset: Vec2::splat(1.5), color: SHADOW }));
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
            // Without a unit nothing is left but a new attempt.
            if !session.world.seats().is_empty() {
                acts.push((words.go_on, Act::Resume));
            }
            for (i, (label, act)) in acts.into_iter().enumerate() {
                c.spawn(button(label, act, i, true));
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
    fn the_newest_messages_come_back_as_far_as_they_fit() {
        let said: Vec<Said> = (0..10).map(|i| Said { from: "HQ".into(), text: format!("{i} {}", "word ".repeat(if i == 9 { 60 } else { 10 })) }).collect();
        let first = |room: Vec2| recalled(&said, room).iter().map(|s| s.text.chars().next().unwrap()).collect::<String>();
        assert_eq!(first(Vec2::new(500.0, 900.0)), "0123456789");
        let few = first(Vec2::new(300.0, 400.0));
        assert!((2..9).contains(&few.len()) && "0123456789".ends_with(&few), "{few}");
        assert!(recalled(&said, Vec2::new(300.0, 400.0)).iter().all(|s| s.text.lines().all(|l| crate::canvas::width(l, MESSAGE) <= 300.0)));
    }

    #[test]
    fn clicks_count_after_a_deliberate_movement() {
        let mut focus = Focus::default();
        assert!(focus.admits(Act::Quit));
        focus.interrupt(0);
        let at = |x: f32| Some(Vec2::new(x, 300.0));
        focus.watch(at(500.0), 1.0);
        focus.watch(at(505.0), 1.0);
        assert!(!focus.admits(Act::Restart) && focus.admits(Act::Resume), "a trembling hand is no movement");
        focus.watch(at(520.0), 0.1);
        assert!(focus.admits(Act::Restart));
        // The mouse still moves the stick when a panel appears.
        focus.interrupt(0);
        focus.watch(at(500.0), 0.1);
        focus.watch(at(700.0), 0.1);
        assert!(!focus.admits(Act::Restart));
        focus.watch(None, 0.3);
        assert!(focus.admits(Act::Restart));
        focus.come_back();
        assert!(!focus.admits(Act::Restart));
        focus.watch(None, 0.5);
        assert!(focus.admits(Act::Restart), "returning to the window needs no movement");
    }

    #[test]
    fn only_a_decided_mission_has_failed() {
        let words = Words::of("en");
        assert_eq!([Some(true), Some(false), None].map(|outcome| verdict(outcome, &words).0), [words.success, words.failure, words.no_unit_left]);
    }

    #[test]
    fn every_ending_is_shown_once() {
        let mut ending = Ending::default();
        assert!(!ending.due((false, false), 100.0));
        assert!(!ending.due((true, false), 101.0) && !ending.due((true, false), 105.0));
        assert!(ending.due((true, false), 106.5));
        // The player goes on and is lost later.
        assert!(!ending.due((true, false), 300.0) && !ending.due((true, true), 301.0));
        assert!(ending.due((true, true), 306.5) && !ending.due((true, true), 400.0));
    }
}
