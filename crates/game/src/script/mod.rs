//! Missions without a player: pictures and films for checking the display, and the measurement of its speed.

mod bench;
mod film;
pub mod scenario;
mod shot;
mod tour;

pub use bench::{BenchPlugin, Places};
pub use film::FilmPlugin;
pub use shot::ShotPlugin;
pub use tour::TourPlugin;

use crate::options::Size;
use crate::scenery::Pending;
use crate::session::Session;
use crate::view::{self, View};
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use kazakiri_sim::UnitId;
use std::path::PathBuf;

/// Picture that the camera draws into instead of a window.
#[derive(Resource, Clone)]
struct Target(ImageRenderTarget);

impl Target {
    fn screenshot(&self) -> Screenshot {
        Screenshot(RenderTarget::Image(self.0.clone()))
    }
}

fn draw_into_image(app: &mut App, size: Size) {
    let mut image = Image::new_target_texture(size.width, size.height, TextureFormat::Rgba8UnormSrgb, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let handle = app.world_mut().resource_mut::<Assets<Image>>().add(image);
    app.insert_resource(Target(ImageRenderTarget { handle, scale_factor: size.scale.unwrap_or(1.0) }));
    app.add_systems(Startup, |mut commands: Commands, target: Res<Target>| {
        commands.spawn((view::camera(), RenderTarget::Image(target.0.clone())));
    });
}

fn save_picture(commands: &mut Commands, target: &Target, path: PathBuf) {
    commands.spawn(target.screenshot()).observe(save_to_disk(path));
}

/// Counts frames in which nothing is missing in the picture any more.
#[derive(Default)]
struct Calm(u32);

impl Calm {
    /// Whether the terrain around the camera has been complete for a number of frames.
    fn lasts(&mut self, pending: &Pending, frames: u32) -> bool {
        self.0 = if pending.0 > 0 { 0 } else { self.0 + 1 };
        self.0 > frames
    }
}

/// Unit by its name in the mission, or a message that lists the names.
fn find(session: &Session, name: &str) -> Result<UnitId, String> {
    session.world.find(name).map(|u| u.id).ok_or_else(|| {
        let names: Vec<&str> = session.world.units().iter().map(|u| u.name.as_str()).filter(|n| !n.is_empty()).collect();
        format!("there is no unit \"{name}\"; the mission has {}", names.join(", "))
    })
}

/// Points the camera at a unit that was named on the command line.
fn follow(world: &mut World, name: &str) -> bool {
    let session = world.resource::<Session>();
    match find(session, name).map(|id| View::follow(session.world.get(id).unwrap())) {
        Ok(view) => {
            world.insert_resource(view);
            true
        }
        Err(message) => {
            eprintln!("error: {message}");
            world.write_message(AppExit::error());
            false
        }
    }
}
