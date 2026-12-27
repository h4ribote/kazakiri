//! Radars that find guns by the shells that they fire.

mod land;
mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::Component;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Command, Contact, Drive, Event, Order, UnitId, World};
use land::land_library;
use support::*;

const LAND: &str = "name = 'Land'\nsize = '80km'\nground = { tree_line = '-1km' }
layers.land = { type = 'plateau', at = [0, 0], radius = '34km', height = '350m', blend = '2km' }";
/// A red howitzer that a human commands, a blue radar, and a blue howitzer without shells on its net.
const UNITS: &str = "[units.gun]\nunit = 'std:red_howitzer'\nside = 'red'\nstart = { at = [0, 0] }
[units.radar]\nunit = 'std:counter_radar'\nside = 'blue'\nstart = { at = [0, 15000] }
[units.answer]\nunit = 'test:silent'\nside = 'blue'\nstart = { at = [1500, 15000] }\n";

fn pack() -> Library {
    let mut library = land_library();
    add_map(&mut library, "test:wide", LAND);
    let mut entry = library.units[&"std:howitzer".into()].clone();
    let mut unit = (*entry.value).clone();
    let Component::Launcher(gun) = &mut unit.components["gun"] else { panic!("the gun is no launcher") };
    gun.count = 0;
    entry.value = unit.into();
    library.units.insert("test:silent".into(), entry);
    library
}

struct Field {
    w: World,
    gun: UnitId,
    radar: UnitId,
    answer: UnitId,
}

impl Field {
    fn new(more: &str, seed: u64) -> Field {
        let w = try_world(pack(), "test:wide", &format!("{UNITS}{more}"), seed).unwrap();
        let [gun, radar, answer] = ["gun", "radar", "answer"].map(|n| id(&w, n));
        let mut field = Field { w, gun, radar, answer };
        field.order(&[Order::Drive(Drive { brake: true, ..Drive::default() }), Order::SetUp(true), Order::Spot(Some(DVec2::new(9000.0, -9000.0)))]);
        field
    }

    fn order(&mut self, orders: &[Order]) {
        let commands: Vec<Command> = orders.iter().map(|o| Command { unit: self.gun, order: o.clone() }).collect();
        self.w.step(&commands);
    }

    /// Fires as often as possible for a time, and returns the number of shots.
    fn fire(&mut self, seconds: f64) -> usize {
        let (gun, end, mut shots) = (part(&self.w, self.gun, "gun"), self.w.time() + seconds, 0);
        while self.w.time() < end {
            let ready = self.w.can_launch(self.gun, gun).is_ok();
            let orders: Vec<Order> = ready.then(|| Order::Launch("gun".into())).into_iter().collect();
            self.order(&orders);
            shots += self.w.events().iter().filter(|e| matches!(e, Event::Launched { by, .. } if *by == self.gun)).count();
        }
        shots
    }

    fn known(&self, by: UnitId) -> Option<&Contact> {
        self.w.known(by).iter().find(|c| c.class == kazakiri_data::unit::Class::Vehicle)
    }

    fn miss(&self, by: UnitId, place: DVec3) -> f64 {
        (self.known(by).expect("a contact").position - place).with_y(0.0).length()
    }
}

#[test]
fn shells_betray_the_gun_that_has_fired_them() {
    let mut misses = [0.0; 2];
    const SEEDS: u64 = 6;
    for seed in 1..=SEEDS {
        let mut f = Field::new("", seed);
        let place = f.w.get(f.gun).unwrap().position;
        run(&mut f.w, 28.0, |_| {});
        assert!(f.known(f.radar).is_none(), "nobody sees the gun itself");
        assert_eq!(f.fire(8.0), 1);
        // Both the radar and the howitzer on its net hear of it.
        for unit in [f.radar, f.answer] {
            let c = f.known(unit).expect("the shell leads to the gun");
            assert!(c.is_traced() && c.hostile && c.velocity == DVec3::ZERO && f.miss(unit, place) < 4.5 * 150.0, "{c:?}");
        }
        misses[0] += f.miss(f.radar, place) / SEEDS as f64;
        assert!(f.fire(120.0) >= 9);
        misses[1] += f.miss(f.radar, place) / SEEDS as f64;
    }
    // One measurement is off by 1% of the 15 km in both directions, and ten of them by a third of that.
    assert!((100.0..290.0).contains(&misses[0]) && misses[1] < misses[0] / 2.0, "{misses:?}");
}

#[test]
fn a_gun_that_moves_on_leaves_a_wrong_contact() {
    let mut f = Field::new("", 3);
    run(&mut f.w, 28.0, |_| {});
    f.fire(40.0);
    let before = f.known(f.radar).unwrap().position;
    let elsewhere = DVec3::new(2000.0, 0.0, 1000.0);
    let place = elsewhere.with_y(f.w.terrain.surface(elsewhere.x, elsewhere.z) + 1.1);
    f.w.put(f.gun, place, DVec3::ZERO);
    run(&mut f.w, 20.0, |_| {});
    assert_eq!(f.known(f.radar).unwrap().at(f.w.time()), before, "nothing tells that it has gone");
    f.fire(30.0);
    assert!(f.miss(f.radar, place) < 600.0 && (f.known(f.radar).unwrap().position - before).length() > 1000.0, "the next shot gives the new place away");
}

#[test]
fn a_look_at_the_gun_counts_for_more_than_its_shells() {
    let scout = "[units.scout]\nunit = 'std:tank'\nside = 'blue'\nstart = { at = [-1500, 0] }\n[units.scout.orders]\nhold_fire = true\n";
    let mut f = Field::new(scout, 2);
    let place = f.w.get(f.gun).unwrap().position;
    run(&mut f.w, 28.0, |_| {});
    f.fire(30.0);
    let c = f.known(f.answer).unwrap();
    assert!(!c.is_traced() && f.miss(f.answer, place) < 15.0, "the scout sees it");
}

#[test]
fn howitzers_answer_the_fire_that_a_radar_has_traced() {
    let battery = "[units.battery]\nunit = 'std:howitzer'\nside = 'blue'\nstart = { at = [-1500, 15000] }\n";
    let mut f = Field::new(battery, 4);
    let battery = id(&f.w, "battery");
    run(&mut f.w, 28.0, |_| {});
    let place = f.w.get(f.gun).unwrap().position;
    f.fire(30.0);
    let answers: Vec<_> = f.w.units().iter().filter_map(|u| u.launch.filter(|l| l.by == battery)?.target).collect();
    assert!(!answers.is_empty() && answers.iter().all(|g| (g.at - place).with_y(0.0).length() < 600.0), "{answers:?}");
}

#[test]
fn a_tank_does_not_fire_flat_at_a_place_that_only_shells_betray() {
    // The tank is near, but nobody sees the gun behind the ridge of a hill.
    let hidden = LAND.to_string() + "\nlayers.hill = { type = 'plateau', at = [0, 1500], radius = '300m', height = '420m', blend = '200m' }";
    let mut library = pack();
    add_map(&mut library, "test:wide", &hidden);
    let near = "[units.tank]\nunit = 'std:tank'\nside = 'blue'\nstart = { at = [0, 3000] }\n[units.tank.orders]\nattack = ['gun']\n";
    let w = try_world(library, "test:wide", &format!("{UNITS}{near}"), 5).unwrap();
    let [gun, radar, answer, tank] = ["gun", "radar", "answer", "tank"].map(|n| id(&w, n));
    let mut f = Field { w, gun, radar, answer };
    f.order(&[Order::Drive(Drive { brake: true, ..Drive::default() }), Order::SetUp(true), Order::Spot(Some(DVec2::new(9000.0, 9000.0)))]);
    let before = f.w.get(tank).unwrap().position;
    f.fire(45.0);
    let t = f.w.get(tank).unwrap();
    assert!(f.known(tank).is_some_and(|c| c.is_traced()), "the tank hears of it");
    assert_eq!(t.equipment[part(&f.w, tank, "gun")].count, 40, "it saves its shells");
    assert!(t.position.z > before.z + 30.0, "it drives toward the place");
}
