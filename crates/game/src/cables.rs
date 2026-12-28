//! Cables on which the sonars of helicopters hang down into the water.

use crate::place::{Origin, Screen, Stage};
use crate::session::Session;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Unit, UnitId};

/// Radius of the cable in metres, which is larger than a real one so that it is seen, and size of the sonar at its end.
const THICK: f32 = 0.025;
const SONAR: [f32; 2] = [0.16, 0.9];
/// Share of the way out up to which the sonar lies in the hull.
const STOWED: f64 = 1e-3;

/// Cable and sonar of every helicopter that has them.
#[derive(Resource, Default)]
struct Cables {
    shown: HashMap<UnitId, [Entity; 2]>,
    looks: Option<([Handle<Mesh>; 2], Handle<StandardMaterial>)>,
}

pub struct CablePlugin;

impl Plugin for CablePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cables>()
            .add_systems(OnExit(Screen::Mission), |mut cables: ResMut<Cables>| cables.shown.clear())
            .add_systems(Update, hang.in_set(Stage::Place).run_if(resource_exists::<Session>.and_then(in_state(Screen::Mission))));
    }
}

/// Upper end of a cable and the length that has run out as far as it is above the water, with whether the sonar at its end is still in the air.
fn reach(session: &Session, unit: &Unit) -> Option<(DVec3, f64, bool)> {
    let (i, _) = unit.dipped().filter(|_| unit.alive())?;
    let out = unit.equipment[i].out;
    if out < STOWED {
        return None;
    }
    let (position, attitude) = session.shown(unit);
    let top = position + attitude * unit.mount(i, 0).at;
    let paid = out * (top.y + session.world.dips_to(unit)?);
    let above = top.y.max(0.0);
    Some((top, paid.min(above), paid < above))
}

fn hang(mut commands: Commands, session: Res<Session>, origin: Res<Origin>, mut cables: ResMut<Cables>, mut meshes: ResMut<Assets<Mesh>>, mut paints: ResMut<Assets<StandardMaterial>>, mut parts: Query<(&mut Transform, &mut Visibility)>) {
    let Cables { shown, looks } = &mut *cables;
    shown.retain(|unit, entities| {
        let stays = session.world.get(*unit).is_some();
        if !stays {
            entities.iter().for_each(|e| commands.entity(*e).despawn());
        }
        stays
    });
    for unit in session.world.units().iter().filter(|u| u.dipped().is_some()) {
        let ([cable, sonar], paint) = looks.get_or_insert_with(|| {
            let paint = StandardMaterial { base_color: Color::srgb(0.05, 0.05, 0.06), perceptual_roughness: 0.8, ..default() };
            ([meshes.add(Cylinder::new(1.0, 1.0)), meshes.add(Cylinder::new(SONAR[0], SONAR[1]))], paints.add(paint))
        });
        let entities = *shown.entry(unit.id).or_insert_with(|| [cable, sonar].map(|mesh| commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(paint.clone()), NotShadowCaster, Visibility::Hidden, Transform::default(), DespawnOnExit(Screen::Mission))).id()));
        let reach = reach(&session, unit);
        for (i, entity) in entities.into_iter().enumerate() {
            let Ok((mut place, mut visible)) = parts.get_mut(entity) else { continue };
            let Some((top, length, _)) = reach.filter(|(.., dry)| i == 0 || *dry) else {
                visible.set_if_neq(Visibility::Hidden);
                continue;
            };
            visible.set_if_neq(Visibility::Inherited);
            let (middle, scale) = if i == 0 { (length / 2.0, Vec3::new(THICK, length as f32, THICK)) } else { (length, Vec3::ONE) };
            place.set_if_neq(Transform { translation: origin.local(top - DVec3::Y * middle), scale, ..default() });
        }
    }
}
