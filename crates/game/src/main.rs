//! The game program: window, content and plugins.

// Release builds for Windows open no console window next to the game.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod canvas;
mod combat;
mod effects;
mod hud;
mod ink;
mod menu;
mod models;
mod options;
mod pace;
mod panels;
mod pilot;
mod place;
mod scenery;
mod script;
mod session;
mod settings;
#[cfg(test)]
mod tests;
mod view;
mod words;

use anyhow::Context;
use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{PowerPreference, RenderCreation, WgpuSettings};
use bevy::window::{ExitCondition, PresentMode, WindowMode, WindowResizeConstraints, WindowResolution};
use bevy::winit::WinitPlugin;
use kazakiri_check::Content;
use kazakiri_data::Problem;
use options::{Scene, Size, Task};
use std::sync::Arc;
use std::time::Duration;

fn start() -> anyhow::Result<AppExit> {
    let options = options::read(std::env::args().skip(1))?;
    let packs = options::packs()?;
    // Mistakes in the packs and the settings only cost what they concern.
    let Content { mut library, kinds, playable, problems, .. } = kazakiri_check::load(&packs);
    let (settings, mistake) = settings::Settings::load(&packs.with_file_name("settings.toml"));
    // Paths are shown from the folder of the game on.
    let home = packs.parent().map_or(String::new(), |p| format!("{}{}", p.display(), std::path::MAIN_SEPARATOR));
    let problems: Vec<String> = mistake.into_iter().chain(problems.iter().map(Problem::to_string)).map(|p| p.replace(&home, "").trim().to_string()).collect();
    problems.iter().for_each(|p| eprintln!("warning: {p}"));
    let menu = menu::Menu::new(&library, &settings.language, playable, problems.clone());
    if let Task::Shots(folder) | Task::Film(folder) | Task::Tour(folder) = &options.task {
        Context::with_context(std::fs::create_dir_all(folder), || folder.display().to_string())?;
    }

    // The first mission lends its map and aircraft to the built-in ones.
    let first = menu.missions.iter().find(|id| menu.playable.contains(*id));
    let Some(mut chosen) = options.mission.clone().or_else(|| first.cloned()) else { anyhow::bail!("no pack contains a mission that can be started\n{}", problems.join("\n")) };
    if !menu.playable.contains(&chosen) {
        anyhow::bail!("mission \"{chosen}\" cannot be started; possible are {}\n{}", menu.playable.iter().map(|m| m.0.as_str()).collect::<Vec<_>>().join(", "), problems.join("\n"));
    }
    if options.task == Task::Bench || (matches!(options.task, Task::Film(_)) && options.mission.is_none()) {
        script::scenario::add(&mut library, &kinds, &chosen)?;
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
        .set(AssetPlugin { file_path: packs.to_string_lossy().into_owned(), ..default() })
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
    furnish(&mut app, session::Content { library: Arc::new(library), kinds, packs }, settings, menu);

    let size = options.size.unwrap_or(Size { width: 1280, height: 720, scale: None });
    match options.task {
        Task::Play => _ = app.insert_resource(hud::Show::at_first()),
        Task::Bench => _ = app.add_plugins(script::BenchPlugin),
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
fn furnish(app: &mut App, content: session::Content, settings: settings::Settings, menu: menu::Menu) {
    app.insert_resource(content).insert_resource(words::Words::of(&settings.language)).insert_resource(settings).insert_resource(menu);
    app.add_plugins((place::PlacePlugin, session::SessionPlugin, pace::PacePlugin, view::ViewPlugin, scenery::SceneryPlugin, models::ModelPlugin, effects::EffectsPlugin));
    app.add_plugins((canvas::CanvasPlugin, ink::InkPlugin, hud::HudPlugin, pilot::PilotPlugin, combat::CombatPlugin, panels::PanelPlugin, menu::MenuPlugin));
}

/// Prints a message and keeps it in a file, because the Windows program has no console.
fn report(message: &str) {
    eprintln!("error: {message}");
    let _ = std::fs::write("error.txt", format!("{message}\n"));
}

fn main() -> AppExit {
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(&info.to_string());
        print(info);
    }));
    start().unwrap_or_else(|e| {
        report(&format!("{e:#}"));
        AppExit::error()
    })
}
