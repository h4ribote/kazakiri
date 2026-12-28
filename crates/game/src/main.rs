//! The game program: window, content and plugins.

// Release builds for Windows open no console window next to the game.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod atlas;
mod cables;
mod canvas;
mod chart;
mod checks;
mod clearing;
mod combat;
mod effects;
mod hands;
mod hud;
mod ink;
mod menu;
mod models;
mod options;
mod pace;
mod panels;
mod place;
mod scenery;
mod script;
mod session;
mod settings;
#[cfg(test)]
mod tests;
mod veil;
mod view;
mod words;
mod wrecks;

use anyhow::Context;
use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{PowerPreference, RenderCreation, WgpuSettings};
use bevy::window::{ExitCondition, PresentMode, WindowMode, WindowResizeConstraints, WindowResolution};
use bevy::winit::WinitPlugin;
use checks::{Checks, Notes};
use kazakiri_check::Definitions;
use kazakiri_data::Id;
use menu::Menu;
use options::{Scene, Size, Task};
use session::Content;
use std::path::PathBuf;
use std::sync::{Arc, Once};
use std::time::Duration;

/// Makes the menu of the missions in the packs that have been read from a folder. The maps are checked until a condition is met or all of them are, and the rest of the checks goes on behind the menu.
fn open(definitions: Definitions, packs: PathBuf, language: &str, mistake: Option<String>, wanted: Option<&Id>, enough: impl Fn(&Menu) -> bool) -> (Content, Menu, Checks) {
    let definitions = Arc::new(definitions);
    let mut content = Content { library: definitions.library.clone(), kinds: definitions.kinds.clone(), terrains: Default::default(), packs };
    // Mistakes in the packs and the settings only cost what they concern.
    let notes = Notes::new(&content, mistake, definitions.problems.clone());
    let mut menu = Menu::new(&content.library, language, definitions.open_missions(), notes.lines());
    let mut checks = Checks::begin(&definitions, &menu, wanted, notes);
    checks.wait(&mut menu, &mut content, enough);
    (content, menu, checks)
}

fn start() -> anyhow::Result<AppExit> {
    let options = options::read(std::env::args().skip(1))?;
    let packs = options::packs()?;
    let (settings, mistake) = settings::Settings::load(&packs.with_file_name("settings.toml"));
    if let Task::Shots(folder) | Task::Film(folder) | Task::Tour(folder) = &options.task {
        Context::with_context(std::fs::create_dir_all(folder), || folder.display().to_string())?;
    }
    // A human waits only for the mission that begins at once, and scripts for everything.
    let plays = options.task == Task::Play;
    let (mut content, menu, checks) = open(kazakiri_check::read(&packs), packs, &settings.language, mistake, options.mission.as_ref(), |menu| plays && options.mission.as_ref().is_none_or(|m| !menu.awaited.contains(m)));

    let problems = || menu.problems.join("\n");
    // The first mission lends its map and aircraft to the built-in ones.
    let first = menu.missions.iter().find(|id| menu.playable.contains(*id) || (plays && options.mission.is_none()));
    let Some(mut chosen) = options.mission.clone().or_else(|| first.cloned()) else { anyhow::bail!("no pack contains a mission that can be started\n{}", problems()) };
    if options.mission.is_some() && !menu.playable.contains(&chosen) {
        let possible = menu.missions.iter().filter(|id| menu.playable.contains(*id) || menu.awaited.contains(*id));
        anyhow::bail!("mission \"{chosen}\" cannot be started; possible are {}\n{}", possible.map(|m| m.0.as_str()).collect::<Vec<_>>().join(", "), problems());
    }
    let (mut town, mut bottom) = (None, None);
    if options.task == Task::Bench || (matches!(options.task, Task::Film(_)) && options.mission.is_none()) {
        let library = Arc::make_mut(&mut content.library);
        let terrain = script::scenario::add(library, &content.kinds, &chosen)?;
        if options.task == Task::Bench {
            town = script::scenario::add_town(library, &content.kinds, &chosen)?;
            bottom = script::scenario::bottom(&terrain);
        }
        chosen = script::scenario::id(if options.task == Task::Bench { 0 } else { 1 });
    }
    let in_menu = if options.task == Task::Play { options.mission.is_none() } else { matches!(options.scene, Scene::Menu | Scene::Problems) };

    let power = if options.igpu { PowerPreference::LowPower } else { PowerPreference::HighPerformance };
    let mut resolution = options.size.map_or(WindowResolution::new(1600, 900), |s| WindowResolution::new(s.width, s.height));
    resolution.set_scale_factor_override(options.size.and_then(|s| s.scale));
    let window = Window {
        title: "Kazakiri".into(),
        resolution,
        // In a smaller window the displays would cover each other.
        resize_constraints: WindowResizeConstraints { min_width: options::SMALLEST[0] as f32, min_height: options::SMALLEST[1] as f32, ..default() },
        present_mode: if options.no_vsync || options.task == Task::Bench { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync },
        mode: if options.fullscreen { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed },
        ..default()
    };
    let headless = options.headless();
    let plugins = DefaultPlugins
        .set(AssetPlugin { file_path: content.packs.to_string_lossy().into_owned(), ..default() })
        .set(RenderPlugin { render_creation: RenderCreation::Automatic(Box::new(WgpuSettings { power_preference: power, ..default() })), ..default() })
        .set(WindowPlugin { primary_window: (!headless).then_some(window), exit_condition: if headless { ExitCondition::DontExit } else { ExitCondition::OnPrimaryClosed }, ..default() });

    let mut app = App::new();
    if headless {
        app.add_plugins(plugins.disable::<WinitPlugin>()).add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO));
    } else {
        app.add_plugins(plugins);
    }
    // Only a human gets another course of events at every start.
    let seed = options.seed.or((options.task != Task::Play).then_some(1));
    app.insert_resource(session::Chosen(chosen)).insert_resource(session::Seed(seed)).insert_resource(view::Samples(settings.antialiasing.samples(options.igpu)));
    app.insert_state(if in_menu { place::Screen::Menu } else { place::Screen::Mission });
    furnish(&mut app, content, settings, menu);
    app.insert_resource(checks);

    let size = options.size.unwrap_or(Size { width: 1280, height: 720, scale: None });
    match options.task {
        Task::Play => _ = app.insert_resource(hud::Show::at_first()),
        Task::Bench => _ = app.add_plugins(script::BenchPlugin(script::Places { town, bottom })),
        Task::Shots(folder) => _ = app.add_plugins(script::ShotPlugin { folder, camera: options.camera, look: options.look, follow: options.follow, after: options.after, scene: options.scene, size }),
        Task::Film(folder) => _ = app.add_plugins(script::FilmPlugin { folder, follow: options.follow, after: options.after }),
        Task::Tour(folder) => _ = app.add_plugins(script::TourPlugin { folder, size }),
    }
    if !headless {
        app.add_systems(Startup, |mut commands: Commands| {
            commands.spawn(view::camera());
        });
    }
    Ok(app.run())
}

/// Adds everything of the game to an app that has the plugins of the engine, a chosen mission and a first screen.
fn furnish(app: &mut App, content: Content, settings: settings::Settings, menu: Menu) {
    app.insert_resource(content).insert_resource(words::Words::of(&settings.language)).insert_resource(settings).insert_resource(menu);
    app.add_plugins((place::PlacePlugin, session::SessionPlugin, pace::PacePlugin, view::ViewPlugin, clearing::ClearingPlugin, scenery::SceneryPlugin, models::ModelPlugin, cables::CablePlugin, veil::VeilPlugin, effects::EffectsPlugin));
    app.add_plugins((chart::ChartPlugin, canvas::CanvasPlugin, ink::InkPlugin, hud::HudPlugin, hands::HandsPlugin, combat::CombatPlugin, atlas::AtlasPlugin, panels::PanelPlugin, menu::MenuPlugin, checks::ChecksPlugin));
}

/// Shows a message in a window of the system, because the Windows program has no console.
#[cfg(all(windows, not(debug_assertions)))]
fn show(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *mut std::ffi::c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    const ERROR_IN_FRONT: u32 = 0x0001_0010;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(message), wide("Kazakiri"));
    // SAFETY: both texts end with a zero and outlive the call, and the window needs no owner.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), ERROR_IN_FRONT) };
}

#[cfg(not(all(windows, not(debug_assertions))))]
fn show(_: &str) {}

/// Prints the message with which the program ends, keeps it in a file, and shows the first one to the player.
fn report(message: &str) {
    static SHOWN: Once = Once::new();
    eprintln!("error: {message}");
    let _ = std::fs::write("error.txt", format!("{message}\n"));
    SHOWN.call_once(|| show(message));
}

fn main() -> AppExit {
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // What fails while definitions are checked becomes one of the problems in the menu, and the game goes on.
        if std::thread::current().name() != Some(kazakiri_check::THREAD) {
            report(&info.to_string());
        }
        print(info);
    }));
    start().unwrap_or_else(|e| {
        report(&format!("{e:#}"));
        AppExit::error()
    })
}
