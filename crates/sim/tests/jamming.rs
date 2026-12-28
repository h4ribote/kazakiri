//! Jammers, which hide others and betray themselves, the missiles that home on radars, and crews that switch theirs off.

mod support;

use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Command, Contact, Event, Order, STEP, UnitId, World};
use support::*;

/// Sea with a flat meadow in the middle.
const MEADOW: &str = "name = 'Meadow'\nsize = '200km'\nlayers.field = { type = 'plateau', at = [0, 0], radius = '6km', height = '20m', blend = '800m' }";

/// Unit without a pilot: its kind, its place in metres to the east, up and to the south, and its velocity.
type Flyer = (&'static str, DVec3, DVec3);

struct Sky {
    w: World,
    flyers: Vec<(UnitId, bool)>,
}

impl Sky {
    /// Red flyers over units of the blue side. A blue jammer among them has orders to use its pods all the time.
    fn new(units: &str, flyers: &[Flyer], seed: u64) -> Sky {
        let mut library = library();
        add_map(&mut library, "test:field", MEADOW);
        add_unit(&mut library, "test:flyer", "name = 'Flyer'\nclass = 'aircraft'\nhealth = 60\nsize = '12m'\nsignature = { front = '4m2', side = '4m2', rear = '4m2' }\nmotion = { type = 'fixed' }");
        let place = |i: usize, kind: &str| if kind == "test:flyer" { format!("{{ at = [{}, 5000] }}", 100 * i) } else { format!("{{ at = [{}, 60000], altitude = '6000m', heading = '180deg', speed = '180m/s' }}", 1000 * i) };
        let text: String = flyers.iter().enumerate().map(|(i, (kind, ..))| format!("[units.flyer_{i}]\nunit = '{kind}'\nside = 'red'\nstart = {}\norders = {{ hold_fire = true{} }}\n", place(i, kind), if *kind == "std:jammer" { ", switches = { jammer_s = true, jammer_x = true }" } else { "" })).collect();
        let mut w = try_world(library, "test:field", &format!("{units}{text}"), seed).unwrap_or_else(|e| panic!("{e}"));
        let ids: Vec<UnitId> = (0..flyers.len()).map(|i| id(&w, &format!("flyer_{i}"))).collect();
        ids.iter().zip(flyers).for_each(|(id, (_, at, velocity))| w.put(*id, *at, *velocity));
        Sky { w, flyers: ids.into_iter().map(|id| (id, true)).collect() }
    }

    /// Lets time pass while the flyers go on straight ahead.
    fn fly(&mut self, seconds: f64) -> Vec<(f64, Event)> {
        let flyers: Vec<(UnitId, DVec3)> = self.flyers.iter().filter(|(_, held)| *held).filter_map(|(id, _)| Some((*id, self.w.get(*id).filter(|u| u.alive())?.velocity))).collect();
        run(&mut self.w, seconds, |w| {
            for (id, velocity) in &flyers {
                if let Some(at) = w.get(*id).filter(|u| u.alive()).map(|u| u.position) {
                    w.put(*id, at + *velocity * STEP, *velocity);
                }
            }
        })
    }

    fn order(&mut self, unit: UnitId, order: Order) -> Vec<Event> {
        self.w.step(&[Command { unit, order }]);
        self.w.events().to_vec()
    }

    fn switch(&mut self, unit: UnitId, component: &str, on: bool) {
        let i = part(&self.w, unit, component);
        self.w.get_mut(unit).unwrap().equipment[i].on = on;
    }

    fn contact(&self, observer: UnitId, of: UnitId) -> Option<Contact> {
        let (now, place) = (self.w.time(), self.w.get(of)?.position);
        self.w.known(observer).iter().find(|c| c.hostile && c.at(now).distance(place) < 5000.0).cloned()
    }

    fn works(&self, unit: UnitId, component: &str) -> bool {
        self.w.get(unit).unwrap().equipment[part(&self.w, unit, component)].works()
    }
}

const TRUCK: &str = "[units.radar]\nunit = 'std:radar_truck'\nside = 'blue'\nstart = { at = [0, 0] }\norders = { hold_fire = true }\n";
const BATTERY: &str = "[units.radar]\nunit = 'std:sam_radar'\nside = 'blue'\nstart = { at = [0, 0] }\nset_up = true\n";

/// Whether a radar truck finds an aircraft at a distance, while a jammer flies at another one and at an angle in degrees beside it.
fn finds(target: f64, jammer: Option<(f64, f64)>) -> bool {
    let place = |distance: f64, degrees: f64| {
        let way = DVec3::new(degrees.to_radians().sin(), 0.0, -degrees.to_radians().cos());
        (way * distance + DVec3::Y * 0.08 * distance, way * -100.0)
    };
    let (at, velocity) = place(target, 0.0);
    let mut flyers: Vec<Flyer> = vec![("test:flyer", at, velocity)];
    flyers.extend(jammer.map(|(distance, degrees)| {
        let (at, velocity) = place(distance, degrees);
        ("std:jammer", at, velocity)
    }));
    let mut sky = Sky::new(TRUCK, &flyers, 1);
    sky.fly(7.0);
    sky.contact(id(&sky.w, "radar"), sky.flyers[0].0).is_some()
}

#[test]
fn a_jammer_hides_those_ahead_of_it_until_they_come_near() {
    assert!(finds(45_000.0, None));
    // In line with the jammer little is left of the reach, beside it more, and far beside it nearly everything.
    assert!(!finds(45_000.0, Some((60_000.0, 0.0))) && !finds(20_000.0, Some((60_000.0, 0.0))));
    assert!(finds(45_000.0, Some((60_000.0, 40.0))));
    // Near the radar the echo is stronger than the noise.
    assert!(finds(9_000.0, Some((60_000.0, 0.0))));
}

#[test]
fn a_jammer_only_reaches_what_lies_ahead_and_betrays_its_direction() {
    let bearing = |velocity: DVec3| {
        let mut sky = Sky::new(TRUCK, &[("std:jammer", DVec3::new(0.0, 5000.0, -60_000.0), velocity)], 1);
        let jammer = sky.flyers[0].0;
        sky.fly(7.0);
        let radar = id(&sky.w, "radar");
        let (own, place) = (sky.w.get(radar).unwrap().position, sky.w.get(jammer).unwrap().position);
        (sky.w.jammed(radar), (place - own).normalize())
    };
    let (heard, toward) = bearing(DVec3::Z * 180.0);
    assert!(heard.len() == 1 && heard[0].angle_between(toward) < 0.05, "{heard:?} instead of {toward}");
    assert!(bearing(DVec3::NEG_Z * 180.0).0.is_empty(), "its pods look away");
}

#[test]
fn a_jammer_finds_the_places_of_radars_that_transmit() {
    let error = |silent: bool, seconds: f64| {
        let mut sky = Sky::new(TRUCK, &[("std:jammer", DVec3::new(-20_000.0, 6000.0, -40_000.0), DVec3::X * 190.0)], 3);
        let radar = id(&sky.w, "radar");
        sky.switch(radar, "air_radar", !silent);
        sky.fly(seconds);
        let place = sky.w.get(radar).unwrap().position;
        let known = sky.w.known(sky.flyers[0].0).iter().find(|c| c.hostile).cloned();
        known.map(|c| c.at(sky.w.time()).distance(place))
    };
    assert_eq!(error(true, 20.0), None, "nobody finds a silent radar");
    let (soon, later) = (error(false, 4.0).unwrap(), error(false, 60.0).unwrap());
    assert!(soon < 4000.0 && later < 500.0 && later < soon, "{soon:.0} m and {later:.0} m");
}

/// A jammer launches a missile at a radar from a distance. Returns whether the radar is lost, and for how many seconds it was silent.
fn duel(units: &str, component: &str, human: bool, seed: u64) -> (bool, f64) {
    let mut sky = Sky::new(units, &[("std:red_jammer", DVec3::new(0.0, 7000.0, -40_000.0), DVec3::Z * 200.0)], seed);
    let (jammer, radar) = (sky.flyers[0].0, id(&sky.w, "radar"));
    if human {
        sky.order(radar, Order::Drive(kazakiri_sim::Drive { brake: true, ..Default::default() }));
    }
    sky.fly(12.0);
    let contact = sky.w.known(jammer).iter().find(|c| c.hostile).expect("the jammer does not find the radar").id;
    sky.order(jammer, Order::Target(Some(contact)));
    let events = sky.order(jammer, Order::Launch("owl".into()));
    assert!(events.iter().any(|e| matches!(e, Event::Launched { .. })), "{events:?}");
    // The jammer turns away, so that only the missile comes near.
    let position = sky.w.get(jammer).unwrap().position;
    sky.w.put(jammer, position, DVec3::NEG_Z * 200.0);
    let (mut silent, dish) = (0.0, part(&sky.w, radar, component));
    for _ in 0..240 {
        sky.fly(0.5);
        if sky.w.get(radar).is_none_or(|u| !u.alive() || !u.equipment[dish].working) {
            return (true, silent);
        }
        silent += if sky.works(radar, component) { 0.0 } else { 0.5 };
    }
    assert!(sky.works(radar, component), "it stays silent for ever");
    (false, silent)
}

#[test]
fn missiles_hit_radars_that_go_on_and_miss_those_that_fall_silent() {
    let lost = |units: &str, component: &str, human: bool| (1..=6).filter(|seed| duel(units, component, human, *seed).0).count();
    // The crew of the radar truck knows no better, and a human has to decide.
    let (truck, human, crew) = (lost(TRUCK, "air_radar", false), lost(BATTERY, "radar", true), lost(BATTERY, "radar", false));
    assert!(truck >= 5 && human >= 5 && crew <= 2, "{truck}, {human} and {crew} of 6 radars are lost");
    let (_, silent) = duel(BATTERY, "radar", false, 1);
    assert!((20.0..100.0).contains(&silent), "it is silent for {silent} s");
}

#[test]
fn missiles_against_radars_get_through_the_armor_of_their_vehicles() {
    for (kind, component, more) in [("std:aa_vehicle", "air_radar", ""), ("std:red_sam_radar", "radar", "set_up = true\n"), ("std:red_counter_radar", "radar", "set_up = true\n")] {
        let units = format!("[units.radar]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = [0, 0] }}\norders = {{ hold_fire = true }}\n{more}");
        let lost = (1..=6).filter(|seed| duel(&units, component, true, *seed).0).count();
        assert!(lost >= 5, "{lost} of 6 radars of {kind} are lost");
    }
}

#[test]
fn a_missile_against_radars_needs_one_that_transmits() {
    let mut sky = Sky::new(TRUCK, &[("std:jammer", DVec3::new(0.0, 7000.0, -40_000.0), DVec3::Z * 200.0)], 1);
    let (jammer, radar) = (sky.flyers[0].0, id(&sky.w, "radar"));
    sky.fly(6.0);
    let contact = sky.w.known(jammer).iter().find(|c| c.hostile).unwrap().id;
    sky.order(jammer, Order::Target(Some(contact)));
    let owl = part(&sky.w, jammer, "owl");
    assert_eq!(sky.w.can_launch(jammer, owl), Ok(()));
    sky.switch(radar, "air_radar", false);
    sky.fly(2.0);
    assert!(sky.w.known(jammer).iter().any(|c| c.id == contact), "it still remembers the place");
    assert_eq!(sky.w.can_launch(jammer, owl), Err(Refusal::Silent));
}

#[test]
fn a_pilot_attacks_radars_from_high_and_afar() {
    // The crew of the battery falls silent in time, and its fire radar does not chase the pilot away.
    for (units, falls) in [(TRUCK, true), (BATTERY, false)] {
        let text = format!("{units}[units.hunter]\nunit = 'std:red_jammer'\nside = 'red'\nstart = {{ at = [0, 90000], altitude = '6000m', heading = '180deg', speed = '200m/s' }}\norders = {{ attack = ['radar'], route = 'home' }}\n[routes.home]\npoints = [[0, 90000]]\nspeed = '200m/s'\naltitude = '6000m'\n");
        let mut sky = Sky::new(&text, &[], 1);
        let (hunter, radar) = (id(&sky.w, "hunter"), id(&sky.w, "radar"));
        let (mut nearest, mut lowest, mut launches, mut noise) = (f64::MAX, f64::MAX, 0, false);
        for _ in 0..500 {
            let fired = sky.fly(1.0).iter().any(|(_, e)| matches!(e, Event::Launched { by, unit, .. } if *by == hunter && sky.w.get(*unit).is_some_and(|m| m.kind.id.0 == "std:red_owl")));
            let pilot = sky.w.get(hunter).unwrap();
            nearest = nearest.min(pilot.position.length());
            noise |= sky.works(hunter, "jammer_s");
            if fired {
                launches += 1;
                lowest = lowest.min(pilot.position.y);
            }
            if sky.w.get(radar).is_none_or(|u| !u.alive()) {
                break;
            }
        }
        assert_eq!(sky.w.get(radar).is_none_or(|u| !u.alive()), falls, "{launches} launches, and the pilot came as near as {nearest:.0} m");
        assert!(launches > 0 && noise && nearest > 25_000.0 && lowest > 4000.0, "{launches} launches, noise {noise}, {nearest:.0} m away and {lowest:.0} m high");
    }
}

#[test]
fn a_jammer_under_orders_to_escort_hides_its_ward() {
    let text = format!("{TRUCK}[units.ward]\nunit = 'std:red_fighter'\nside = 'red'\nstart = {{ at = [0, 70000], altitude = '5000m', heading = '180deg', speed = '220m/s' }}\norders = {{ route = 'over', hold_fire = true }}\n[units.cover]\nunit = 'std:red_jammer'\nside = 'red'\nstart = {{ at = [0, 74000], altitude = '5000m', heading = '180deg', speed = '220m/s' }}\norders = {{ escort = 'ward' }}\n[routes.over]\npoints = [[0, -60000]]\nspeed = '220m/s'\naltitude = '5000m'\n");
    let mut sky = Sky::new(&text, &[], 1);
    let (cover, ward) = (id(&sky.w, "cover"), id(&sky.w, "ward"));
    let mut on = false;
    for _ in 0..90 {
        sky.fly(1.0);
        on |= sky.works(cover, "jammer_s");
    }
    let line = sky.w.get(ward).unwrap().position - sky.w.get(cover).unwrap().position;
    assert!(on && line.length() < 4000.0 && line.normalize().dot(DVec3::Z) > 0.8, "noise {on}, {line:.0} behind");
}
