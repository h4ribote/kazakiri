//! Components that come out before they work, and the classes that empty lists leave out.

mod range;

use kazakiri_data::quantity::Duration;
use kazakiri_data::unit::{Class, Component};
use kazakiri_data::{Library, Unit};
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Command, Kinds, Order, UnitId, World};
use range::*;

/// The library with a changed copy of a unit under another name.
fn with(library: &Library, from: &str, name: &str, change: impl Fn(&mut Unit)) -> Library {
    let mut library = library.clone();
    let mut entry = library.units[&from.into()].clone();
    let mut unit = (*entry.value).clone();
    change(&mut unit);
    entry.value = unit.into();
    library.units.insert(name.into(), entry);
    library
}

/// Station whose antennas need four seconds to come out.
fn masts(on: bool) -> Library {
    with(&range().library, "test:station", "test:mast", |u| {
        for component in u.components.values_mut() {
            match component {
                Component::Radar(r) => (r.setup, r.on) = (Some(Duration(4.0)), on),
                Component::Datalink(l) => l.setup = Some(Duration(4.0)),
                _ => {}
            }
        }
    })
}

fn open_sea(library: &Library) -> World {
    World::new(library, &Kinds::new(library).unwrap(), &"test:sea".into(), 1).unwrap()
}

fn switch(w: &mut World, unit: UnitId, component: &str, on: bool) {
    w.step(&[Command { unit, order: Order::Switch(component.into(), on) }]);
}

fn out(w: &World, unit: UnitId, component: &str) -> f64 {
    w.get(unit).unwrap().input(&format!("{component}.out")).unwrap()
}

#[test]
fn an_antenna_works_only_while_it_is_out() {
    let mut w = open_sea(&masts(true));
    let mast = add(&mut w, "test:mast", BLUE, at(0.0, 0.0, 25.0), DVec3::ZERO);
    let plane = add(&mut w, "test:plane", RED, at(0.0, 30.0, 3000.0), DVec3::ZERO);
    let looks = |w: &World| w.known(mast).first().map(|c| c.seen);
    run(&mut w, 1.0);
    assert!(out(&w, mast, "radar") == 1.0 && looks(&w).is_some(), "what is on at first is out already");
    switch(&mut w, mast, "radar", false);
    run(&mut w, 2.0);
    assert!((out(&w, mast, "radar") - 0.5).abs() < 0.03 && w.time() - looks(&w).unwrap() > 1.5, "switched off, it is silent at once and goes back");
    assert!(w.threats(plane).is_empty());
    // Halfway back it needs only half of the time.
    switch(&mut w, mast, "radar", true);
    run(&mut w, 1.7);
    assert!(out(&w, mast, "radar") < 1.0 && w.time() - looks(&w).unwrap() > 3.0 && w.threats(plane).is_empty());
    run(&mut w, 1.0);
    assert!(out(&w, mast, "radar") == 1.0 && w.time() - looks(&w).unwrap() < 0.6 && !w.threats(plane).is_empty());
}

#[test]
fn an_antenna_that_starts_off_is_stowed() {
    let mut w = open_sea(&masts(false));
    let mast = add(&mut w, "test:mast", BLUE, at(0.0, 0.0, 25.0), DVec3::ZERO);
    assert_eq!((out(&w, mast, "radar"), out(&w, mast, "link")), (0.0, 1.0));
    run(&mut w, 5.0);
    assert_eq!(out(&w, mast, "radar"), 0.0);
    switch(&mut w, mast, "radar", true);
    run(&mut w, 10.0);
    assert_eq!(out(&w, mast, "radar"), 1.0);
    // A broken one stays where it is.
    w.get_mut(mast).unwrap().equipment[0].working = false;
    switch(&mut w, mast, "radar", false);
    run(&mut w, 2.0);
    assert_eq!(out(&w, mast, "radar"), 1.0);
}

#[test]
fn orders_decide_whether_an_antenna_is_out_at_the_start() {
    let mut library = masts(true);
    let id = "test:sea".into();
    let mut mission = library.missions[&id].clone();
    let mut value = (*mission.value).clone();
    let name = value.units.iter().find(|(_, p)| !p.waits).map(|(name, _)| name.clone()).unwrap();
    let placement = &mut value.units[&name];
    placement.unit = "test:mast".into();
    placement.orders.switches.insert("radar".into(), false);
    mission.value = value.into();
    library.missions.insert(id, mission);
    let w = open_sea(&library);
    let mast = w.find(&name).unwrap().id;
    assert_eq!((out(&w, mast, "radar"), out(&w, mast, "link")), (0.0, 1.0));
}

#[test]
fn a_stowed_link_hears_nothing() {
    let library = masts(true);
    let library = with(&library, "test:listener", "test:receiver", |u| {
        for component in u.components.values_mut() {
            if let Component::Datalink(l) = component {
                l.setup = Some(Duration(3.0));
            }
        }
    });
    let mut w = open_sea(&library);
    add(&mut w, "test:station", BLUE, at(0.0, 0.0, 100.0), DVec3::ZERO);
    let member = add(&mut w, "test:receiver", BLUE, at(10.0, 0.0, 100.0), DVec3::ZERO);
    add(&mut w, "test:plane", RED, at(0.0, 30.0, 3000.0), DVec3::ZERO);
    let link = w.get(member).unwrap().kind.equipment.iter().find(|e| matches!(e.spec, Component::Datalink(_))).unwrap().name.clone();
    switch(&mut w, member, &link, false);
    run(&mut w, 5.0);
    assert!(w.known(member).is_empty());
    switch(&mut w, member, &link, true);
    run(&mut w, 2.5);
    assert!(w.known(member).is_empty(), "it still comes out");
    run(&mut w, 2.0);
    assert!(!w.known(member).is_empty());
}

#[test]
fn a_hushed_radar_is_silent_and_stays_out() {
    let mut w = open_sea(&masts(true));
    let mast = add(&mut w, "test:mast", BLUE, at(0.0, 0.0, 25.0), DVec3::ZERO);
    let plane = add(&mut w, "test:plane", RED, at(0.0, 30.0, 3000.0), DVec3::ZERO);
    w.get_mut(mast).unwrap().equipment[0].hushed = true;
    run(&mut w, 2.0);
    assert!(w.known(mast).is_empty() && w.threats(plane).is_empty() && out(&w, mast, "radar") == 1.0);
    w.get_mut(mast).unwrap().equipment[0].hushed = false;
    run(&mut w, 1.0);
    assert!(!w.known(mast).is_empty() && !w.threats(plane).is_empty());
}

#[test]
fn weapons_that_still_come_out_say_so() {
    let mut w = sea();
    let jet = add(&mut w, "std:interceptor", BLUE, at(0.0, 0.0, 1000.0), DVec3::NEG_Z * 240.0);
    let chaff = w.get(jet).unwrap().kind.component("chaff").unwrap();
    assert_eq!(w.can_launch(jet, chaff), Ok(()));
    w.get_mut(jet).unwrap().equipment[chaff].out = 0.4;
    assert_eq!(w.can_launch(jet, chaff), Err(Refusal::Folded));
    w.get_mut(jet).unwrap().equipment[chaff].count = 0;
    assert_eq!(w.can_launch(jet, chaff), Err(Refusal::Empty), "waiting would not help");
}

#[test]
fn empty_lists_leave_out_what_runs_and_lies_in_the_water() {
    for class in Class::ALL {
        let ordinary = !matches!(class, Class::Shell | Class::Torpedo | Class::Mine);
        assert_eq!((class.sought(&[]), class.attacked(&[])), (ordinary, ordinary || class == Class::Shell), "{class}");
        assert!(class.sought(&[class]) && class.attacked(&[class]) && !class.sought(&[Class::Ship]) == (class != Class::Ship));
    }
    // A radar finds a mine that swims only if its list names it.
    let seen = |detects: &[Class]| {
        let library = with(&range().library, "test:echo", "test:swimming", |u| u.class = Class::Mine);
        let library = with(&library, "test:station", "test:searcher", |u| {
            let Component::Radar(radar) = &mut u.components["radar"] else { panic!("not a radar") };
            radar.detects = detects.to_vec();
        });
        let mut w = open_sea(&library);
        let radar = add(&mut w, "test:searcher", BLUE, at(0.0, 0.0, 100.0), DVec3::ZERO);
        add(&mut w, "test:swimming", RED, at(0.0, 5.0, 3.0), DVec3::ZERO);
        run(&mut w, 0.2);
        w.known(radar).iter().map(|c| c.class).collect::<Vec<_>>()
    };
    assert_eq!((seen(&[]), seen(&[Class::Ship, Class::Mine])), (vec![], vec![Class::Mine]));
}
