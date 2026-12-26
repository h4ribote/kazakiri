//! Order of a frame, and the conversion of world positions to those of the renderer.
//!
//! The origin of the renderer follows the camera in large steps, because single precision is too coarse far away from it. It is settled in `Stage::View`, and everything that depends on it is placed in `Stage::Place`.

use crate::session::Session;
use bevy::prelude::*;
use kazakiri_sim::glam::DVec3;

/// Distance between possible positions of the render origin.
const GRID: f64 = 1024.0;

#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Screen {
    #[default]
    Menu,
    Mission,
}

/// Parts of a mission. Input and simulation run only in `Running`.
#[derive(SubStates, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[source(Screen = Screen::Mission)]
pub enum Phase {
    /// Models and terrain arrive behind a veil.
    #[default]
    Loading,
    Running,
    Paused,
    /// The outcome is shown.
    Result,
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum Stage {
    Input,
    Simulate,
    /// Chooses the camera position and with it the render origin of the frame.
    View,
    /// Places everything relative to that origin.
    Place,
    /// Draws displays on top of the placed scene.
    Display,
}

/// World position of an entity that rarely moves. Its transform follows the origin.
#[derive(Component)]
pub struct Anchor(pub DVec3);

/// World position of the render origin.
#[derive(Resource, Default)]
pub struct Origin(pub DVec3);

/// World position of the camera.
#[derive(Resource, Default)]
pub struct Viewpoint(pub DVec3);

impl Origin {
    pub fn local(&self, p: DVec3) -> Vec3 {
        (p - self.0).as_vec3()
    }

    pub fn is_far_from(&self, eye: DVec3) -> bool {
        (eye - self.0).abs().max_element() > GRID * 0.75
    }

    pub fn move_to(&mut self, eye: DVec3) {
        self.0 = (eye / GRID).round() * GRID;
    }
}

pub struct PlacePlugin;

impl Plugin for PlacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Origin>()
            .init_resource::<Viewpoint>()
            .add_sub_state::<Phase>()
            // A mission that cannot begin has no session.
            .configure_sets(Update, (Stage::Input, Stage::Simulate, Stage::View, Stage::Place, Stage::Display).chain().run_if(in_state(Screen::Mission).and_then(resource_exists::<Session>)))
            .configure_sets(Update, (Stage::Input, Stage::Simulate).run_if(in_state(Phase::Running)))
            .add_systems(Update, place_anchors.in_set(Stage::Place));
    }
}

pub fn place_anchors(origin: Res<Origin>, mut anchored: Query<(Ref<Anchor>, &mut Transform)>) {
    for (anchor, mut t) in &mut anchored {
        if origin.is_changed() || anchor.is_changed() {
            t.translation = origin.local(anchor.0);
        }
    }
}
