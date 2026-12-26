//! The game program: window, content and plugins.

// Release builds for Windows open no console window next to the game.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod models;
mod options;
mod pilot;
mod place;
mod scenery;
mod script;
mod session;
mod settings;
mod view;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{PowerPreference, RenderCreation, WgpuSettings};
use bevy::window::{ExitCondition, PresentMode, WindowMode, WindowResolution};
use bevy::winit::WinitPlugin;
use kazakiri_data::Library;
use kazakiri_sim::Kinds;
use std::sync::Arc;
use std::time::Duration;

fn start() -> anyhow::Result<AppExit> {
    let options = options::read()?;
    let packs = options::packs()?;
    let library = Library::load(&packs)?;
    options::check(&library)?;
    kazakiri_terrain::check(&library)?;
    let kinds = Kinds::new(&library)?;
    let settings = settings::Settings::load(&packs.with_file_name("settings.toml"))?;
    let mission = options.first_mission(&library)?;

    let power = if options.igpu { PowerPreference::LowPower } else { PowerPreference::HighPerformance };
    let window = Window {
        title: "Kazakiri".into(),
        resolution: WindowResolution::new(1600, 900),
        present_mode: if options.no_vsync { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync },
        mode: if options.fullscreen { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed },
        ..default()
    };
    let headless = options.shots.is_some();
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
    app.insert_resource(session::Content { library: Arc::new(library), kinds }).insert_resource(session::Chosen(mission)).insert_resource(settings).init_state::<place::Screen>();
    app.add_plugins((place::PlacePlugin, session::SessionPlugin, view::ViewPlugin, scenery::SceneryPlugin, models::ModelPlugin, pilot::PilotPlugin));
    app.add_systems(OnEnter(place::Screen::Menu), |mut screen: ResMut<NextState<place::Screen>>| screen.set(place::Screen::Mission));
    if let Some(folder) = options.shots {
        app.add_plugins(script::ShotPlugin { folder, camera: options.camera, after: options.after });
    } else {
        app.add_systems(Startup, |mut commands: Commands| {
            commands.spawn(view::camera());
        });
    }
    Ok(app.run())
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
