//! Vehicles of an air defence battery that see and fire only together, and radars that lead others.

mod land;
mod support;

use kazakiri_data::unit::component::LinkMode;
use kazakiri_data::unit::{Class, Component, Unit};
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Command, Contact, Drive, Event, Order, STEP, UnitId, World};
use land::land_library;
use support::*;

const RADAR: &str = "[units.radar]\nunit = 'std:sam_radar'\nside = 'blue'\nstart = { at = [0, 0] }\nset_up = true\n";
const LAUNCHER: &str = "[units.launcher]\nunit = 'std:sam_launcher'\nside = 'blue'\nstart = { at = [250, -150] }\nset_up = true\n";
const COMMAND: &str = "[units.command]\nunit = 'std:sam_command'\nside = 'blue'\nstart = { at = [-250, -200] }\nset_up = true\n";
/// A search radar on the common net of the side, and a tank that only listens there.
const OUTPOST: &str = "[units.outpost]\nunit = 'std:radar_truck'\nside = 'blue'\nstart = { at = [2500, 1500] }\n";
const TANK: &str = "[units.tank]\nunit = 'std:tank'\nside = 'blue'\nstart = { at = [-1500, -1500] }\norders = { hold_fire = true }\n";
const RED: &str = "[units.radar]\nunit = 'std:red_sam_radar'\nside = 'blue'\nstart = { at = [0, 0] }\nset_up = true
[units.launcher]\nunit = 'std:red_sam_launcher'\nside = 'blue'\nstart = { at = [250, -150] }\nset_up = true\n";

/// Battery on a meadow, and aircraft without a pilot.
struct Sky {
    w: World,
    flyers: Vec<UnitId>,
}

impl Sky {
    /// Every flyer starts at a place, given in metres to the east, up and to the south, with a velocity.
    fn new(units: &str, flyers: &[(DVec3, DVec3)], seed: u64) -> Sky {
        let mut library = land_library();
        add_unit(&mut library, "test:flyer", "name = 'Flyer'\nclass = 'aircraft'\nhealth = 60\nsize = '12m'\nsignature = { front = '5m2', side = '5m2', rear = '5m2' }\nmotion = { type = 'fixed' }");
        let text: String = (0..flyers.len()).map(|i| format!("[units.flyer_{i}]\nunit = 'test:flyer'\nside = 'red'\nstart = {{ at = [{}, 8000] }}\n", 100 * i)).collect();
        let mut w = try_world(library, "test:meadow", &format!("{units}{text}"), seed).unwrap_or_else(|e| panic!("{e}"));
        let ids: Vec<UnitId> = (0..flyers.len()).map(|i| id(&w, &format!("flyer_{i}"))).collect();
        ids.iter().zip(flyers).for_each(|(id, (at, velocity))| put(&mut w, *id, *at, *velocity));
        Sky { w, flyers: ids }
    }

    /// Lets the flyers go on for a time, after a change of all of them before every step.
    fn fly(&mut self, seconds: f64, mut change: impl FnMut(&mut World, UnitId)) -> Vec<(f64, Event)> {
        let flyers = self.flyers.clone();
        run(&mut self.w, seconds, |w| {
            for id in flyers.iter().copied().filter(|id| w.get(*id).is_some_and(|u| u.alive())).collect::<Vec<_>>() {
                change(w, id);
                let u = w.get(id).unwrap();
                let (at, velocity) = (u.position + u.velocity * STEP, u.velocity);
                put(w, id, at, velocity);
            }
        })
    }

    fn unit(&self, name: &str) -> UnitId {
        id(&self.w, name)
    }

    fn knows(&self, name: &str) -> Option<&Contact> {
        self.w.known(self.unit(name)).iter().find(|c| c.hostile)
    }

    fn alive(&self) -> usize {
        self.flyers.iter().filter(|id| self.w.get(**id).is_some_and(|u| u.alive())).count()
    }

    /// Whether a component does its work.
    fn works(&self, name: &str, component: &str) -> bool {
        let unit = self.unit(name);
        self.w.get(unit).unwrap().equipment[part(&self.w, unit, component)].works()
    }
}

fn launches(events: &[(f64, Event)]) -> usize {
    events.iter().filter(|(_, e)| matches!(e, Event::Launched { .. })).count()
}

fn keep(_: &mut World, _: UnitId) {}

/// Flyer that comes from the north at a distance.
fn from_north(distance: f64) -> (DVec3, DVec3) {
    (DVec3::new(500.0, 6000.0, -distance), DVec3::Z * 220.0)
}

#[test]
fn the_vehicles_of_a_battery_only_fight_together() {
    for (units, fires, tells) in [([RADAR, LAUNCHER, COMMAND], true, true), ([RADAR, LAUNCHER, ""], true, false), (["", LAUNCHER, COMMAND], false, false), ([RADAR, "", COMMAND], false, true)] {
        let mut sky = Sky::new(&format!("{}{TANK}", units.concat()), &[from_north(50_000.0)], 1);
        let events = sky.fly(8.0, keep);
        assert_eq!((launches(&events), sky.knows("tank").is_some()), (0, tells), "the command vehicle tells the side: {units:?}");
        let events = sky.fly(110.0, keep);
        assert_eq!((launches(&events) > 0, sky.alive()), (fires, !fires as usize), "{units:?}");
    }
}

#[test]
fn batteries_hit_far_away() {
    for (units, distance, seeds) in [(format!("{RADAR}{LAUNCHER}"), 50_000.0, 6), (RED.to_string(), 42_000.0, 6)] {
        let mut kills = 0;
        for seed in 1..=seeds {
            let mut sky = Sky::new(&units, &[from_north(distance)], seed);
            sky.fly(100.0, keep);
            kills += 1 - sky.alive();
        }
        assert!(kills + 1 >= seeds as usize, "{kills} of {seeds} from {distance} m");
    }
}

#[test]
fn a_launcher_does_not_fire_at_what_is_only_passed_on() {
    let mut sky = Sky::new(&format!("{LAUNCHER}{COMMAND}{OUTPOST}"), &[from_north(38_000.0)], 1);
    let launcher = sky.unit("launcher");
    let events = sky.fly(40.0, keep);
    let contact = sky.knows("launcher").expect("the command vehicle passes the report on");
    assert!(launches(&events) == 0 && !contact.is_lit(sky.w.time()));
    // The same holds for a human in it.
    let contact = contact.id;
    let orders = [Order::Drive(Drive { brake: true, ..Drive::default() }), Order::Target(Some(contact))];
    sky.w.step(&orders.map(|order| Command { unit: launcher, order }));
    sky.fly(15.0, keep);
    let component = part(&sky.w, launcher, "launcher");
    assert_eq!(sky.w.can_launch(launcher, component), Err(Refusal::Unlit));
}

#[test]
fn a_human_launches_by_hand_at_what_the_radar_holds() {
    let mut sky = Sky::new(&format!("{RADAR}{LAUNCHER}"), &[from_north(45_000.0)], 1);
    let launcher = sky.unit("launcher");
    let order = |sky: &mut Sky, order: Order| {
        sky.w.step(&[Command { unit: launcher, order }]);
        sky.w.events().iter().filter(|e| matches!(e, Event::Launched { .. })).count()
    };
    order(&mut sky, Order::Drive(Drive { brake: true, ..Drive::default() }));
    let events = sky.fly(25.0, keep);
    assert_eq!(launches(&events), 0, "the crew leaves the missiles to the human");
    let contact = sky.knows("launcher").unwrap().id;
    order(&mut sky, Order::Target(Some(contact)));
    sky.fly(15.0, keep);
    assert_eq!(sky.w.can_launch(launcher, part(&sky.w, launcher, "launcher")), Ok(()));
    assert_eq!(order(&mut sky, Order::Launch("launcher".into())), 1);
    sky.fly(60.0, keep);
    assert_eq!(sky.alive(), 0);
}

#[test]
fn missiles_need_the_radar_until_they_hit() {
    // The target flies a slow curve, which nobody could foretell.
    let curve = |w: &mut World, id: UnitId| {
        let u = w.get_mut(id).unwrap();
        u.velocity = kazakiri_sim::glam::DQuat::from_rotation_y(0.05 * STEP) * u.velocity;
    };
    let alive = |silent: bool| {
        let mut alive = 0;
        for seed in 1..=5 {
            let mut sky = Sky::new(&format!("{RADAR}{LAUNCHER}"), &[from_north(40_000.0)], seed);
            let radar = sky.unit("radar");
            let i = part(&sky.w, radar, "radar");
            let start = (0..60).find(|_| launches(&sky.fly(1.0, curve)) > 0).expect("it fires");
            assert!(start < 30);
            sky.fly(8.0, curve);
            if silent {
                sky.w.get_mut(radar).unwrap().equipment[i].on = false;
            }
            sky.fly(60.0, curve);
            alive += sky.alive();
        }
        alive
    };
    assert_eq!((alive(false), alive(true)), (0, 5));
}

#[test]
fn a_radar_is_silent_while_others_watch_for_it() {
    // Without the command vehicle, or without anybody outside who searches, the crew has to look itself.
    for (units, silent) in [([RADAR, COMMAND, OUTPOST], true), ([RADAR, COMMAND, TANK], false), ([RADAR, OUTPOST, ""], false)] {
        let sky = &mut Sky::new(&units.concat(), &[(DVec3::new(0.0, 6000.0, -160_000.0), DVec3::Z * 220.0)], 1);
        sky.fly(12.0, keep);
        assert_eq!(sky.works("radar", "radar"), !silent, "{units:?}");
    }
    // A report about a target nearby wakes it, and it goes on for a while after the last one.
    let mut sky = Sky::new(&[RADAR, COMMAND, OUTPOST].concat(), &[(DVec3::new(0.0, 6000.0, -160_000.0), DVec3::ZERO)], 1);
    sky.fly(5.0, keep);
    let flyer = sky.flyers[0];
    put(&mut sky.w, flyer, DVec3::new(0.0, 6000.0, -35_000.0), DVec3::Z * 220.0);
    sky.fly(8.0, keep);
    assert!(sky.works("radar", "radar") && sky.knows("radar").is_some_and(|c| c.is_lit(sky.w.time())));
    put(&mut sky.w, flyer, DVec3::new(0.0, 6000.0, -160_000.0), DVec3::ZERO);
    sky.fly(8.0, keep);
    assert!(sky.works("radar", "radar"));
    sky.fly(16.0, keep);
    assert!(!sky.works("radar", "radar"));
    // A human decides alone.
    let radar = sky.unit("radar");
    sky.w.step(&[Command { unit: radar, order: Order::Drive(Drive { brake: true, ..Drive::default() }) }]);
    sky.fly(1.0, keep);
    assert!(sky.works("radar", "radar"));
}

#[test]
fn relays_do_not_send_reports_in_a_circle() {
    let second = COMMAND.replace("command", "second").replace("[-250", "[-450").replace("std:sam_second", "std:sam_command");
    let mut sky = Sky::new(&format!("{LAUNCHER}{COMMAND}{second}{OUTPOST}{TANK}"), &[from_north(35_000.0)], 1);
    sky.fly(8.0, keep);
    assert!(["launcher", "tank", "command", "second"].iter().all(|n| sky.knows(n).is_some()));
    let outpost = sky.unit("outpost");
    let radar = part(&sky.w, outpost, "air_radar");
    sky.w.get_mut(outpost).unwrap().equipment[radar].on = false;
    let seen = sky.knows("outpost").unwrap().seen;
    sky.fly(3.0, keep);
    assert_eq!(sky.knows("launcher").map(|c| c.seen), Some(seen));
    sky.fly(12.0, keep);
    assert!(["launcher", "tank", "command", "second"].iter().all(|n| sky.knows(n).is_none()), "nothing keeps an old report alive");
}

#[test]
fn the_dish_of_the_red_radar_serves_one_target_after_the_other() {
    let flyers = [(DVec3::new(0.0, 5000.0, -36_000.0), DVec3::Z * 200.0), (DVec3::new(-38_000.0, 5000.0, 0.0), DVec3::X * 200.0)];
    let mut sky = Sky::new(RED, &flyers, 2);
    let mut most = 0;
    for _ in 0..130 {
        sky.fly(1.0, keep);
        let now = sky.w.time();
        most = most.max(sky.w.known(sky.unit("launcher")).iter().filter(|c| c.hostile && c.is_lit(now)).count());
    }
    assert_eq!((most, sky.alive()), (1, 0));
}

#[test]
fn the_dish_gives_up_a_target_that_it_cannot_see() {
    // The near one flies below the horizon of the dish, and only an observer elsewhere tells of it.
    let flyers = [(DVec3::new(0.0, 5000.0, -45_000.0), DVec3::ZERO), (DVec3::new(20_000.0, 5.0, 0.0), DVec3::ZERO)];
    let mut sky = Sky::new(RED, &flyers, 1);
    let (side, low) = (sky.w.side("blue").unwrap(), sky.flyers[1]);
    let radar = sky.unit("radar");
    let director = part(&sky.w, radar, "director");
    sky.w.get_mut(sky.flyers[0]).unwrap().velocity = DVec3::Z * 60.0;
    let mut turned = vec![];
    for _ in 0..12 {
        for _ in 0..4 {
            sky.w.observe(side, low);
            sky.fly(1.0, |_, _| {});
        }
        turned.push(sky.w.get(radar).unwrap().equipment[director].azimuth);
    }
    assert!(turned[1] > 1.4 && turned.last().unwrap().abs() < 0.2, "{turned:?}");
}

#[test]
fn a_control_radar_leads_those_who_listen() {
    // The gun and the command vehicle listen to the control radar. The tank only exchanges reports with its like.
    let guns = "[units.gun]\nunit = 'std:red_aa_vehicle'\nside = 'blue'\nstart = { at = [2000, 1000] }\n[units.command]\nunit = 'std:red_sam_command'\nside = 'blue'\nstart = { at = [-250, -200] }\nset_up = true\n";
    let control = "[units.control]\nunit = 'std:control_radar'\nside = 'blue'\nstart = { at = [0, 1000] }\n";
    let mut sky = Sky::new(&format!("{RED}{guns}{control}{TANK}"), &[from_north(130_000.0)], 1);
    sky.fly(60.0, keep);
    assert!(sky.knows("gun").is_none() && sky.works("radar", "radar"), "the dish of the control radar is still folded, and the battery has to look itself");
    sky.fly(30.0, keep);
    let (now, target) = (sky.w.time(), sky.w.get(sky.flyers[0]).unwrap().position);
    for listener in ["gun", "command", "launcher"] {
        let contact = sky.knows(listener).unwrap_or_else(|| panic!("the {listener} is not led"));
        assert!(contact.at(now).distance(target) < 3000.0 && !contact.is_lit(now), "{contact:?}");
    }
    assert!(!sky.works("radar", "radar") && sky.knows("tank").is_none());
    // Without the control radar nobody watches for them any more.
    let control = sky.unit("control");
    let radar = part(&sky.w, control, "radar");
    sky.w.get_mut(control).unwrap().equipment[radar].working = false;
    sky.fly(35.0, keep);
    assert!(sky.knows("gun").is_none() && sky.works("radar", "radar"));
}

#[test]
fn every_red_ship_hears_the_control_radar() {
    let library = library();
    let hears = |unit: &Unit| unit.components.values().any(|c| matches!(c, Component::Datalink(d) if d.net == "control" && d.mode == LinkMode::Listen));
    let ships: Vec<_> = library.units.iter().filter(|(id, u)| id.0.starts_with("std:red_") && u.value.class == Class::Ship).collect();
    assert!(ships.len() > 5);
    let deaf: Vec<&str> = ships.iter().filter(|(_, u)| !hears(&u.value)).map(|(id, _)| id.0.as_str()).collect();
    assert_eq!(deaf, Vec::<&str>::new());
}
