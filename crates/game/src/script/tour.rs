//! A mission carried out by the automatic pilot, with pictures of what happens.

use super::{Calm, Target, draw_into_image, save_picture};
use crate::combat::can_be_target;
use crate::options::Size;
use crate::place::{Phase, Stage};
use crate::scenery::Pending;
use crate::session::{Scripted, Session, tick};
use crate::view::{Subject, View, extent};
use bevy::prelude::*;
use bevy::render::view::screenshot::Screenshot;
use kazakiri_data::unit::Class;
use kazakiri_data::unit::component::RadarRole;
use kazakiri_sim::event::Status;
use kazakiri_sim::flight::facing;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Event, Kind, Order, Unit, UnitId, World as Sim};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const STEP: f64 = 1.0 / 30.0;
/// Steps between two frames of the renderer while nothing is photographed.
const STEPS_PER_FRAME: usize = 300;
const MOST_PICTURES: usize = 60;
/// Pictures of events of the same kind.
const MOST_ALIKE: usize = 2;
/// Regular pictures between the events.
const ROUTINE: f64 = 60.0;
/// The tour ends at this time even if the mission does not.
const LONGEST: f64 = 40.0 * 60.0;
/// Time that the tour goes on after the end.
const EPILOGUE: f64 = 8.0;

/// Picture that is due at a time.
#[derive(Clone, Debug)]
struct Plan {
    due: f64,
    name: String,
    subject: Subject,
}

#[derive(Resource)]
struct Tour {
    folder: PathBuf,
    plans: Vec<Plan>,
    /// The picture for which the camera stands ready.
    current: Option<String>,
    calm: Calm,
    taken: usize,
    /// Number of events of each kind that have been met so far.
    met: BTreeMap<String, usize>,
    /// Every unit that has existed, because events can name units that are already gone.
    cast: BTreeMap<UnitId, Actor>,
    ends: Option<f64>,
    log: Log,
    started: bool,
}

/// Everything that happened, line by line in `tour.txt`. A line is there as soon as it is added, so that an interrupted tour leaves its beginning.
struct Log(Result<File, String>);

impl Log {
    fn new(folder: &Path) -> Log {
        let path = folder.join("tour.txt");
        Log(File::create(&path).map_err(|e| format!("{}: {e}", path.display())))
    }

    fn add(&mut self, now: f64, line: &str) {
        if let Ok(file) = &mut self.0
            && let Err(e) = writeln!(file, "{now:8.2} {line}")
        {
            self.0 = Err(format!("tour.txt: {e}"));
        }
    }
}

/// Carries out a mission without a window or a player. Pictures and `tour.txt` go to a folder.
pub struct TourPlugin {
    pub folder: PathBuf,
    pub size: Size,
}

impl Plugin for TourPlugin {
    fn build(&self, app: &mut App) {
        draw_into_image(app, self.size);
        app.insert_resource(Scripted).insert_resource(Tour { folder: self.folder.clone(), plans: vec![], current: None, calm: Calm::default(), taken: 0, met: BTreeMap::new(), cast: BTreeMap::new(), ends: None, log: Log::new(&self.folder), started: false });
        app.add_systems(Update, travel.after(Stage::Simulate).before(Stage::View).run_if(resource_exists::<State<Phase>>.and_then(not(in_state(Phase::Loading)))));
    }
}

/// Unit with its name for the log and for files.
#[derive(Clone)]
struct Actor {
    name: String,
    kind: Arc<Kind>,
}

impl Actor {
    fn new(unit: &Unit) -> Actor {
        let kind = unit.kind.clone();
        let name = if unit.name.is_empty() { format!("{}-{}", kind.id.0.split(':').next_back().unwrap_or_default(), unit.id.0) } else { unit.name.clone() };
        Actor { name, kind }
    }

    fn class(&self) -> Class {
        self.kind.def.class
    }

    fn component(&self, index: usize) -> &str {
        &self.kind.equipment[index].name
    }
}

/// Camera beside a place, at a distance that fits what is there.
fn beside(world: &Sim, at: DVec3, size: f64) -> Subject {
    let offset = DVec3::new(0.8, 0.28, 0.6).normalize() * (size * 1.5 + 60.0);
    let mut eye = at + offset;
    eye.y = eye.y.max(world.terrain.surface(eye.x, eye.z) + 6.0);
    Subject::Place { eye, turn: facing(at - eye) }
}

impl Tour {
    fn plan(&mut self, due: f64, name: String, subject: Subject) {
        if self.taken + self.plans.len() < MOST_PICTURES {
            self.plans.push(Plan { due, name, subject });
        }
    }

    /// Counts an event of a kind and tells whether it is one of the first.
    fn is_new(&mut self, kind: String) -> bool {
        let count = self.met.entry(kind).or_default();
        *count += 1;
        *count <= MOST_ALIKE
    }

    /// Writes down what happened and plans pictures of it.
    fn watch(&mut self, session: &Session) {
        let world = &session.world;
        let now = world.time();
        for unit in world.units() {
            self.cast.entry(unit.id).or_insert_with(|| Actor::new(unit));
        }
        for threat in world.threats(world.player()) {
            if threat.role != RadarRole::Search && self.met.insert(format!("{:?} warning", threat.role), 1).is_none() {
                self.plan(now + 0.4, format!("warning-{:?}", threat.role).to_lowercase(), Subject::Player);
            }
        }
        for event in &session.events {
            if let Some(line) = self.report(session, event) {
                self.log.add(now, &line);
            }
        }
        let over = world.mission().outcome.is_some() || world.seats().is_empty();
        if over {
            self.ends.get_or_insert(now + EPILOGUE);
        }
        if ((now / STEP).round() as u64).is_multiple_of((ROUTINE / STEP).round() as u64) {
            self.plan(now, format!("minute-{:02.0}", now / 60.0), Subject::Player);
        }
    }

    /// Plans pictures of an event and describes it, unless it is of no interest.
    fn report(&mut self, session: &Session, event: &Event) -> Option<String> {
        let world = &session.world;
        let now = world.time();
        let actor = |tour: &Tour, id: &UnitId| tour.cast.get(id).cloned();
        Some(match event {
            Event::Launched { by, component, unit } => {
                let (shooter, launched) = (actor(self, by)?, actor(self, unit)?);
                let new = self.is_new(format!("launch of {} by {}", shooter.component(*component), shooter.name));
                if new && launched.class() == Class::Decoy {
                    self.plan(now + 1.0, format!("release-by-{}", shooter.name), Subject::Unit(*by));
                } else if new {
                    self.plan(now + 0.25, format!("launch-by-{}", shooter.name), Subject::Unit(*by));
                    self.plan(now + 2.0, format!("flight-of-{}", launched.name), Subject::Unit(*unit));
                }
                format!("{} launches {}", shooter.name, launched.name)
            }
            Event::Destroyed { unit, by } => {
                let lost = actor(self, unit)?;
                let gone = session.events.iter().find_map(|e| if let Event::Gone { unit: u, at } = e { (u == unit).then_some(*at) } else { None });
                if let Some(at) = world.get(*unit).map(|u| u.position).or(gone).filter(|_| lost.class() != Class::Decoy) {
                    let place = beside(world, at, extent(&lost.kind));
                    self.plan(now + 0.35, format!("end-of-{}", lost.name), place);
                    if !matches!(lost.class(), Class::Missile | Class::Shell) {
                        self.plan(now + 6.0, format!("wreck-of-{}", lost.name), place);
                    }
                }
                let killer = by.and_then(|b| actor(self, &b)).map(|k| format!(" by {}", k.name));
                format!("{} is destroyed{}", lost.name, killer.unwrap_or_default())
            }
            Event::Loaded { unit, by } => format!("{} gets into {}", actor(self, unit)?.name, actor(self, by)?.name),
            Event::Unloaded { unit, by } => {
                let (cargo, carrier) = (actor(self, unit)?, actor(self, by)?);
                self.plan(now + 0.5, format!("exit-of-{}", cargo.name), Subject::Unit(*unit));
                format!("{} gets out of {}", cargo.name, carrier.name)
            }
            Event::Served { unit, goods, done } => format!("{} {} {goods:?}", actor(self, unit)?.name, if *done { "has enough" } else { "begins to get" }),
            Event::Damaged { unit, damage, .. } => {
                let hit = actor(self, unit)?;
                if !matches!(hit.class(), Class::Missile | Class::Shell) && *damage > 1.0 && self.is_new(format!("hit on {}", hit.name)) {
                    self.plan(now + 0.3, format!("hit-on-{}", hit.name), Subject::Unit(*unit));
                }
                format!("{} takes {damage:.0} damage", hit.name)
            }
            Event::Fired { by, component, .. } => {
                let shooter = actor(self, by)?;
                let gun = format!("{} of {}", shooter.component(*component), shooter.name);
                if !self.is_new(gun.clone()) {
                    return None;
                }
                self.plan(now + 0.1, format!("guns-of-{}", shooter.name), Subject::Unit(*by));
                format!("{gun} fires")
            }
            Event::ComponentLost { unit, component } => {
                let hit = actor(self, unit)?;
                format!("{} loses {}", hit.name, hit.component(*component))
            }
            Event::Detected { side, contact } => {
                let c = world.picture(*side).get(*contact)?;
                let player = session.player();
                if player.and_then(|u| u.side) == Some(*side) && can_be_target(c) {
                    self.plan(now + 0.5, format!("detected-{}", contact.0), Subject::Player);
                }
                format!("{} detects contact {} ({:?}), {:.0} m from the player", world.side_name(*side).get("en"), contact.0, c.class, player.map_or(f64::NAN, |u| u.position.distance(c.position)))
            }
            Event::Heard { side, contact } => format!("{} hears contact {} in the water", world.side_name(*side).get("en"), contact.0),
            Event::PingHeard { unit, contact } => format!("{} hears a ping of contact {}", actor(self, unit)?.name, contact.0),
            Event::Message { text, .. } => {
                self.plan(now + 0.5, "message".into(), Subject::Player);
                format!("message: {}", text.get("en"))
            }
            Event::Objective { name, status } => {
                if *status != Status::Hidden {
                    self.plan(now + 0.5, format!("objective-{name}"), Subject::Player);
                }
                format!("objective {name} is {status:?}")
            }
            Event::Ended { success } => format!("the mission ends with {}", if *success { "success" } else { "failure" }),
            Event::Boarded(unit) => format!("the player takes over {}", actor(self, unit)?.name),
            Event::Refused { unit, component, reason } => format!("{} cannot use {component}: {reason:?}", actor(self, unit)?.name),
            Event::Appeared(_) | Event::Struck { .. } | Event::Exploded { .. } | Event::Gone { .. } => return None,
        })
    }

    fn over(&self, now: f64) -> bool {
        now > self.ends.unwrap_or(LONGEST)
    }
}

fn travel(world: &mut World) {
    if !world.resource::<Tour>().started {
        let mut session = world.resource_mut::<Session>();
        let player = session.world.player();
        session.order(player, Order::Release);
        let mut tour = world.resource_mut::<Tour>();
        tour.started = true;
        tour.plan(1.0, "start".into(), Subject::Player);
    }
    if world.resource::<Tour>().current.is_some() {
        if let Err(e) = world.run_system_cached(photograph) {
            error!("{e}");
        }
        return;
    }
    if *world.resource::<State<Phase>>() == Phase::Result {
        // The last picture has been taken.
        let tour = world.resource::<Tour>();
        println!("{} pictures", tour.taken);
        let exit = match &tour.log.0 {
            Ok(_) => AppExit::Success,
            Err(e) => {
                eprintln!("error: {e}");
                AppExit::error()
            }
        };
        world.write_message(exit);
        return;
    }
    for _ in 0..STEPS_PER_FRAME {
        succeed(&mut world.resource_mut::<Session>());
        tick(world, STEP);
        world.resource_scope(|world, mut tour: Mut<Tour>| tour.watch(world.resource::<Session>()));
        let now = world.resource::<Session>().world.time();
        let mut tour = world.resource_mut::<Tour>();
        if let Some(i) = tour.plans.iter().position(|p| p.due <= now) {
            let plan = tour.plans.remove(i);
            return pose(world, plan);
        }
        if tour.over(now) {
            tour.current = Some("result".into());
            world.resource_mut::<NextState<Phase>>().set(Phase::Result);
            return;
        }
    }
}

/// Goes on with the next unit after the loss of the player's, and leaves it to its automatic pilot.
fn succeed(session: &mut Session) {
    let own = session.world.player();
    if session.events.iter().any(|e| matches!(e, Event::Boarded(_))) {
        session.order(own, Order::Release);
    } else if !session.player().is_some_and(|u| u.alive())
        && let Some(next) = session.seat(1)
    {
        session.board(next);
    }
}

/// Points the camera at the subject of a picture, if it still exists.
fn pose(world: &mut World, plan: Plan) {
    let session = world.resource::<Session>();
    let view = match plan.subject {
        Subject::Player => session.player().map(View::behind),
        Subject::Unit(id) => session.world.get(id).map(View::follow),
        place => Some(View { subject: place, ..default() }),
    };
    let Some(view) = view else { return };
    world.insert_resource(view);
    world.resource_mut::<Tour>().current = Some(plan.name);
}

/// Waits for the scenery around the camera and takes the picture.
fn photograph(mut commands: Commands, mut tour: ResMut<Tour>, session: Res<Session>, target: Res<Target>, pending: Res<Pending>, saving: Query<(), With<Screenshot>>) {
    if tour.calm.0 > PATIENCE {
        // The picture is on its way to the disk.
        if saving.is_empty() {
            tour.current = None;
            tour.calm = Calm::default();
        }
        return;
    }
    if tour.calm.lasts(&pending, PATIENCE) {
        let name = tour.current.clone().unwrap_or_default();
        let file = format!("{:03}-{name}.png", tour.taken);
        save_picture(&mut commands, &target, tour.folder.join(&file));
        tour.taken += 1;
        tour.log.add(session.world.time(), &format!("picture {file}"));
    }
}

/// Complete frames before a picture is taken.
const PATIENCE: u32 = 6;

#[cfg(test)]
mod tests {
    use super::*;

    fn tour(folder: &Path) -> Tour {
        Tour { folder: folder.into(), plans: vec![], current: None, calm: Calm::default(), taken: 0, met: BTreeMap::new(), cast: BTreeMap::new(), ends: None, log: Log::new(folder), started: true }
    }

    #[test]
    fn interrupted_tours_leave_what_has_happened() {
        let folder = tempfile::tempdir().unwrap();
        let mut session = crate::session::tests::afloat();
        let mut tour = tour(folder.path());
        session.events = vec![Event::Ended { success: true }];
        tour.watch(&session);
        // The tour still goes on.
        assert_eq!(std::fs::read_to_string(folder.path().join("tour.txt")).unwrap(), "    0.00 the mission ends with success\n");
        assert!(tour.log.0.is_ok() && Log::new(&folder.path().join("none")).0.is_err());
    }

    #[test]
    fn tours_go_on_with_the_next_unit() {
        let mut session = crate::session::tests::afloat();
        let own = session.world.player();
        let ship = session.world.get_mut(own).unwrap();
        (ship.health, ship.destroyed) = (0.0, Some(0.0));
        for _ in 0..3 {
            succeed(&mut session);
            session.advance(STEP);
        }
        let unit = session.player().unwrap();
        assert!(unit.name == "tank" && !unit.manned);
    }

    #[test]
    fn number_of_pictures_is_limited() {
        let folder = tempfile::tempdir().unwrap();
        let mut tour = tour(folder.path());
        tour.taken = MOST_PICTURES - 2;
        (0..9).for_each(|i| tour.plan(i as f64, "x".into(), Subject::Player));
        assert_eq!(tour.plans.len(), 2);
    }

    #[test]
    fn tours_end_after_the_mission_or_at_the_limit() {
        let folder = tempfile::tempdir().unwrap();
        let mut tour = tour(folder.path());
        assert!(!tour.over(LONGEST - 1.0) && tour.over(LONGEST + 1.0));
        tour.ends = Some(100.0);
        assert!(!tour.over(99.0) && tour.over(101.0));
    }
}
