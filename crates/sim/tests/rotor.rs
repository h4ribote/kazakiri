//! Flights of helicopters in the hands of a pilot, from the hover to landings without engines.

use kazakiri_data::quantity::{Duration, Length, Speed};
use kazakiri_data::unit::motion::Helicopter as Spec;
use kazakiri_sim::flight::Crash;
use kazakiri_sim::glam::{DQuat, DVec2, DVec3};
use kazakiri_sim::rotor::{Helicopter, SLOPE, State, Steer, Wish};
use kazakiri_sim::{STEP, air};
use kazakiri_terrain::Terrain;
use kazakiri_testing::{entry, library};

fn spec() -> Spec {
    let text = "center = [0, 2.2, 6.6]\nhull = [[0, 1, 0.3], [0, 0.6, 5], [0, 2, 15.4], [-2.6, 1.9, 6], [2.6, 1.9, 6], [0, 4, 14]]\nrotor = { at = [0, 4.6, 6.6], radius = '7.25m' }\nmass = { empty = '7.6t', fuel = '1.2t' }\nfuel_flow = '0.18kg/s'\ncontacts = [[-1.12, 0, 4.35], [1.12, 0, 4.35], [0, 0, 14.78]]\nmax_speed = '300km/h'\nclimb_rate = '10m/s'\nceiling = '4500m'\nturn_rate = '60deg/s'\nmax_load = 2.5";
    (*entry::<Spec>(text).value).clone()
}

fn craft() -> Helicopter {
    Helicopter::solve(spec()).unwrap()
}

/// Level ground 20 m above the sea in the middle, and a cone whose flanks grow steeper toward its top in the north.
fn land() -> Terrain {
    let map = "name = 'Land'\nsize = '20km'\nlayers.field = { type = 'plateau', at = [0, 0], radius = '3km', height = '20m', blend = '500m' }\nlayers.hill = { type = 'plateau', at = [0, 2000], radius = '20m', height = '320m', blend = '700m' }";
    Terrain::new(&entry(map), &library()).unwrap()
}

fn speed(ahead: f64, aside: f64) -> Wish {
    Wish { steer: Steer::Speed { ahead, aside }, ..Wish::HOVER }
}

fn climb(climb: f64) -> Wish {
    Wish { climb, ..Wish::HOVER }
}

/// Lets a pilot fly for a time. The second function sees every step.
fn fly(craft: &Helicopter, land: &Terrain, s: &mut State, seconds: f64, pilot: impl Fn(&State) -> Wish, mut each: impl FnMut(f64, &State)) {
    for i in 0..(seconds / STEP).round() as usize {
        s.step(craft, land, &pilot(s));
        each(i as f64 * STEP, s);
    }
}

fn flying(craft: &Helicopter, altitude: f64, speed: f64) -> State {
    State::airborne(craft, DVec3::Y * altitude, DVec3::NEG_Z * speed, DQuat::IDENTITY)
}

/// Above the level ground with the wheels at a height.
fn above(craft: &Helicopter, height: f64, speed: f64) -> State {
    flying(craft, 20.0 + craft.spec.center.y + height, speed)
}

fn tilt(s: &State) -> f64 {
    (s.attitude * DVec3::Y).angle_between(DVec3::Y).to_degrees()
}

/// Angle between the nose and the path over the ground, positive when the helicopter slides to the right.
fn slip(s: &State) -> f64 {
    let ahead = (s.attitude * DVec3::NEG_Z).with_y(0.0);
    ahead.cross(DVec3::Y).dot(s.velocity).atan2(ahead.dot(s.velocity)).to_degrees()
}

#[test]
fn a_hover_stays_where_it_is() {
    let (craft, sea) = (craft(), Terrain::sea());
    let mut s = flying(&craft, 100.0, 0.0);
    let start = s.position;
    fly(&craft, &sea, &mut s, 60.0, |_| Wish::HOVER, |_, s| assert!(s.position.distance(start) < 0.2 && tilt(s) < 0.5, "{:?}", s.position));
    assert!((s.load - 1.0).abs() < 1e-3 && s.fuel < *craft.spec.mass.fuel - 5.0);
}

#[test]
fn stated_speeds_are_reached_and_left_again() {
    let (craft, sea) = (craft(), Terrain::sea());
    let fastest = *craft.spec.max_speed;
    let mut s = flying(&craft, 300.0, 0.0);
    let mut quick = None;
    let level = |s: &State| assert!((s.position.y - 300.0).abs() < 2.0 && tilt(s) < 26.0, "{:.1} m, tilt {:.1}", s.position.y, tilt(s));
    fly(&craft, &sea, &mut s, 120.0, |_| speed(1.0, 0.0), |t, s| {
        level(s);
        quick = quick.or((s.velocity.length() > 0.9 * fastest).then_some(t));
    });
    assert!((s.velocity.length() / fastest - 1.0).abs() < 0.02, "{:.1} m/s", s.velocity.length());
    assert!(quick.is_some_and(|t| (15.0..35.0).contains(&t)), "{quick:?}");

    let from = s.position;
    fly(&craft, &sea, &mut s, 40.0, |_| Wish::HOVER, |_, s| {
        level(s);
        assert!(s.velocity.z < 0.2, "swings back with {:.1} m/s", s.velocity.z);
    });
    assert!(s.velocity.length() < 0.05 && (300.0..900.0).contains(&s.position.distance(from)), "stops after {:.0} m", s.position.distance(from));

    for (wish, right, back) in [(speed(0.0, 1.0), 12.0, 0.0), (speed(0.0, -1.0), -12.0, 0.0), (speed(-1.0, 0.0), 0.0, 15.0)] {
        let mut s = flying(&craft, 100.0, 0.0);
        fly(&craft, &sea, &mut s, 15.0, |_| wish, |_, _| {});
        assert!(s.velocity.distance(DVec3::new(right, 0.0, back)) < 0.3, "{:?}", s.velocity);
    }
}

#[test]
fn climbs_end_where_the_pilot_lets_go() {
    let (craft, sea) = (craft(), Terrain::sea());
    for direction in [1.0, -1.0] {
        let mut s = flying(&craft, 500.0, 0.0);
        fly(&craft, &sea, &mut s, 15.0, |_| climb(direction), |_, _| {});
        assert!((s.velocity.y * direction - 10.0).abs() < 0.3, "{:.1} m/s", s.velocity.y);
        let (from, mut farthest) = (s.position.y, 0.0f64);
        fly(&craft, &sea, &mut s, 12.0, |_| Wish::HOVER, |_, s| farthest = farthest.max((s.position.y - from) * direction));
        let end = (s.position.y - from) * direction;
        assert!(farthest < 16.0 && farthest - end < 0.5 && s.velocity.y.abs() < 0.1, "goes on for {farthest:.1} m and ends at {end:.1} m");
    }
}

#[test]
fn the_ceiling_is_the_highest_hover() {
    let (craft, sea) = (craft(), Terrain::sea());
    let after = |altitude: f64, wish: Wish| {
        let mut s = flying(&craft, altitude, 0.0);
        fly(&craft, &sea, &mut s, 90.0, |_| wish, |_, _| {});
        s.position.y
    };
    assert!((after(4400.0, Wish::HOVER) - 4400.0).abs() < 2.0);
    assert!(after(5400.0, Wish::HOVER) < 5200.0, "too high to stay");
    let top = after(4300.0, climb(1.0));
    assert!((4450.0..4900.0).contains(&top), "climbs to {top:.0} m, a little above the ceiling because it burns fuel");
}

#[test]
fn the_ground_and_speed_help_the_rotor() {
    let craft = craft();
    let density = air::at(0.0).density;
    let [low, middle, high] = [0.0, 10.0, 100.0].map(|h| craft.strongest(density, h, 0.0));
    assert!(low > 1.08 * high && middle > high && middle < 1.03 * high, "{low:.0} {middle:.0} {high:.0}");
    let [slow, fast] = [0.0, 30.0].map(|v| craft.strongest(density, 100.0, v));
    assert!(fast > 1.2 * slow);
    // The cushion of air stays behind.
    assert!((craft.strongest(density, 0.0, 40.0) / fast - 1.0).abs() < 1e-6);
}

#[test]
fn turns_do_not_slide() {
    let (craft, sea) = (craft(), Terrain::sea());
    let mut s = flying(&craft, 100.0, 0.0);
    fly(&craft, &sea, &mut s, 3.0, |_| Wish { turn: 1.0, ..Wish::HOVER }, |_, s| assert!(s.velocity.length() < 0.1));
    assert!(((s.attitude * s.spin).y.to_degrees() + 60.0).abs() < 1.0, "turns to the right");
    for v in [20.0, 45.0, 75.0] {
        for turn in [1.0, -1.0] {
            let mut s = flying(&craft, 200.0, v);
            let share = v / *craft.spec.max_speed;
            let (mut slide, mut most) = (0.0f64, 0.0f64);
            fly(&craft, &sea, &mut s, 6.0, |_| Wish { turn, ..speed(share, 0.0) }, |t, s| {
                (slide, most) = (slide.max(if t > 3.0 { slip(s).abs() } else { 0.0 }), most.max(tilt(s)));
            });
            let turned = DVec3::NEG_Z.cross(s.velocity).y.atan2(DVec3::NEG_Z.dot(s.velocity)).to_degrees() * -turn;
            assert!(slide < 8.0 && most < 45.0, "at {v} m/s: slides by {slide:.1} degrees with a tilt of {most:.1}");
            let possible = 6.0 * (air::GRAVITY * 40f64.to_radians().tan() / v).to_degrees();
            assert!((0.65 * possible..possible).contains(&turned), "at {v} m/s: the path turned by {turned:.0} of {possible:.0} degrees");
            assert!((s.position.y - 200.0).abs() < 2.0 && (s.velocity.length() - v).abs() < 0.1 * v + 2.0);
        }
    }
}

#[test]
fn the_stick_tilts_the_helicopter() {
    let (craft, sea) = (craft(), Terrain::sea());
    let stick = |x: f64, y: f64| Wish { steer: Steer::of_stick(DVec2::new(x, y)), ..Wish::HOVER };
    // Pushed forward it reaches the stated speed, half way less.
    let [full, half] = [-1.0, -0.6].map(|y| {
        let mut s = flying(&craft, 200.0, 0.0);
        fly(&craft, &sea, &mut s, 90.0, |_| stick(0.0, y), |_, s| assert!((s.position.y - 200.0).abs() < 2.0));
        assert!(slip(&s).abs() < 0.5);
        s
    });
    assert!((full.velocity.length() / *craft.spec.max_speed - 1.0).abs() < 0.07, "{:.1} m/s", full.velocity.length());
    assert!((0.4..0.85).contains(&(half.velocity.length() / full.velocity.length())));

    // To the side it banks, and the nose follows the path.
    let mut s = half.clone();
    let mut banked = None;
    fly(&craft, &sea, &mut s, 8.0, |_| stick(1.0, -0.6), |t, s| {
        banked = banked.or(((s.attitude * DVec3::X).y < -0.55).then_some(t));
        assert!(t < 2.0 || slip(s).abs() < 3.0, "slides by {:.1} degrees", slip(s));
    });
    assert!(banked.is_some_and(|t| t < 1.6), "{banked:?}");
    let turned = half.velocity.angle_between(s.velocity).to_degrees();
    assert!(turned > 50.0 && s.velocity.x > 0.0, "turned by {turned:.0} degrees");

    // Released it goes on level, and pulled back it slows down.
    let (mut free, mut pulled) = (full.clone(), full.clone());
    fly(&craft, &sea, &mut free, 5.0, |_| stick(0.0, 0.0), |_, _| {});
    fly(&craft, &sea, &mut pulled, 5.0, |_| stick(0.0, 1.0), |_, _| {});
    assert!(tilt(&free) < 1.0 && free.velocity.length() > 0.75 * full.velocity.length());
    assert!(pulled.velocity.length() < free.velocity.length() - 15.0);
}

#[test]
fn a_released_stick_ends_a_slow_flight() {
    let (craft, sea) = (craft(), Terrain::sea());
    let mut s = flying(&craft, 50.0, 8.0);
    fly(&craft, &sea, &mut s, 15.0, |_| Wish { steer: Steer::of_stick(DVec2::ZERO), ..Wish::HOVER }, |_, s| assert!(tilt(s) < 25.0));
    assert!(s.velocity.length() < 0.2, "{:.2} m/s", s.velocity.length());
}

#[test]
fn a_descent_under_power_ends_in_a_soft_landing() {
    let (craft, land) = (craft(), land());
    for (from, ahead) in [(80.0, 0.0), (15.0, 0.0), (3.0, 0.0), (30.0, 0.1)] {
        let mut s = above(&craft, from, 0.0);
        let mut sink = None;
        let mut last = 0.0;
        fly(&craft, &land, &mut s, 40.0, |_| Wish { climb: -1.0, ..speed(ahead, 0.0) }, |_, s| {
            sink = sink.or(s.on_ground.then_some(last));
            last = -s.velocity.y;
        });
        assert!(s.crash.is_none() && s.on_ground, "from {from} m: {:?}", s.crash);
        assert!(sink.unwrap() < 1.5 && s.velocity.length() < 1e-6 && tilt(&s) < 0.1);
        assert!((s.position.y - 20.0 - craft.spec.center.y).abs() < 0.02, "stands at {:.2} m", s.position.y);
        // It stays until the pilot asks for a climb.
        let place = s.position;
        fly(&craft, &land, &mut s, 5.0, |_| speed(1.0, 0.0), |_, s| assert!(s.on_ground && s.position.distance(place) < 0.02));
        fly(&craft, &land, &mut s, 6.0, |_| climb(0.5), |_, _| {});
        assert!(!s.on_ground && s.crash.is_none() && s.position.y > place.y + 15.0);
    }
}

#[test]
fn slopes_decide_whether_it_can_land() {
    let (craft, land) = (craft(), land());
    let (mut landed, mut refused) = (0, 0);
    for north in (1300..2100).step_by(25) {
        for heading in [0.0, 1.3, 2.9] {
            let (x, z) = (60.0, -north as f64);
            let slope = land.normal(x, z).angle_between(DVec3::Y);
            let mut s = State::airborne(&craft, DVec3::new(x, land.ground(x, z) + 60.0, z), DVec3::ZERO, DQuat::from_rotation_y(heading));
            fly(&craft, &land, &mut s, 60.0, |_| climb(-1.0), |_, _| {});
            let degrees = slope.to_degrees();
            assert!(s.crash.is_none(), "{:?} on a slope of {degrees:.0} degrees", s.crash);
            if slope < 0.85 * SLOPE {
                assert!(s.on_ground && (s.attitude * DVec3::Y).angle_between(land.normal(x, z)).to_degrees() < 2.0, "on {degrees:.0} degrees: tilt {:.1}", tilt(&s));
                landed += 1;
            } else if slope > 1.15 * SLOPE {
                assert!(!s.on_ground && s.velocity.length() < 0.3 && s.position.y > land.ground(x, z) + 1.0, "on {degrees:.0} degrees");
                refused += 1;
            }
        }
    }
    assert!(landed > 5 && refused > 20, "{landed} landings and {refused} refusals");
}

/// Flies on without engines and slows down at a height. Gives the crash, or `None` after a landing that the helicopter survives.
fn without_engines(craft: &Helicopter, land: &Terrain, height: f64, v: f64, flare: f64) -> Option<Crash> {
    let mut s = above(craft, height, v);
    s.broken = true;
    let mut steps = 0;
    while !s.on_ground && s.crash.is_none() {
        let low = s.position.y - 20.0 < flare;
        s.step(craft, land, &speed(if low { 0.0 } else { 30.0 / *craft.spec.max_speed }, 0.0));
        steps += 1;
        assert!(steps < 120 * 120, "never comes down");
    }
    s.crash
}

#[test]
fn a_descent_without_engines_is_steady() {
    let (craft, sea) = (craft(), Terrain::sea());
    let mut s = flying(&craft, 1500.0, 30.0);
    s.broken = true;
    fly(&craft, &sea, &mut s, 60.0, |_| speed(30.0 / *craft.spec.max_speed, 0.0), |t, s| {
        assert!(t < 15.0 || (-14.0..-9.0).contains(&s.velocity.y) && (0.9..1.05).contains(&s.rotor), "after {t:.0} s: {:.1} m/s, rotor {:.2}", s.velocity.y, s.rotor);
    });
    // Falling straight down costs much more height than gliding.
    let mut hover = flying(&craft, 1500.0, 0.0);
    hover.broken = true;
    fly(&craft, &sea, &mut hover, 60.0, |_| Wish::HOVER, |_, _| {});
    assert!(hover.crash.is_none() && hover.velocity.y < s.velocity.y - 4.0, "{:.1} m/s", hover.velocity.y);
    // An engine that has no fuel is no better than a broken one.
    let mut dry = flying(&craft, 1500.0, 30.0);
    dry.fuel = 0.0;
    fly(&craft, &sea, &mut dry, 20.0, |_| Wish::HOVER, |_, _| {});
    assert!(!dry.driven() && dry.velocity.y < -5.0);
}

#[test]
fn height_and_speed_decide_a_landing_without_engines() {
    let (craft, land) = (craft(), land());
    for (height, v) in [(40.0, 30.0), (150.0, 30.0), (300.0, 0.0), (300.0, 70.0), (3.0, 0.0)] {
        assert_eq!(without_engines(&craft, &land, height, v, 40.0), None, "from {height} m with {v} m/s");
    }
    for (height, v) in [(20.0, 0.0), (40.0, 0.0), (70.0, 0.0)] {
        assert_eq!(without_engines(&craft, &land, height, v, 40.0), Some(Crash::HardLanding), "from {height} m with {v} m/s");
    }
    // Slowing down too high uses up the store of the rotor before the ground is there.
    assert_eq!(without_engines(&craft, &land, 150.0, 30.0, 90.0), Some(Crash::HardLanding));
}

#[test]
fn flying_into_something_ends_the_flight() {
    let (craft, land, sea) = (craft(), land(), Terrain::sea());
    // Under power nobody gets into the water, and without engines everybody does.
    for (broken, end) in [(false, None), (true, Some(Crash::Water))] {
        let mut s = flying(&craft, 4.0, 0.0);
        s.broken = broken;
        fly(&craft, &sea, &mut s, 10.0, |_| climb(-1.0), |_, _| {});
        assert_eq!(s.crash, end, "broken {broken}");
    }
    let mut s = above(&craft, 30.0, 40.0);
    fly(&craft, &land, &mut s, 60.0, |_| speed(0.5, 0.0), |_, _| {});
    assert_eq!(s.crash, Some(Crash::Ground), "the hill stands in the way");
    // The rotor reaches a cliff while the wheels are still over level ground.
    let map = "name = 'Cliff'\nsize = '20km'\nlayers.field = { type = 'plateau', at = [0, 0], radius = '3km', height = '20m', blend = '500m' }\nlayers.cliff = { type = 'plateau', at = [0, 1000], radius = '200m', height = '90m', blend = '15m' }";
    let land = Terrain::new(&entry(map), &library()).unwrap();
    let mut s = above(&craft, 6.0, 0.0);
    s.position.z = -760.0;
    fly(&craft, &land, &mut s, 60.0, |_| speed(0.03, 0.0), |_, _| {});
    assert_eq!(s.crash, Some(Crash::Ground));
    assert!(land.ground(s.position.x, s.position.z) < 21.0 && land.ground(s.position.x, s.position.z - *craft.spec.rotor.radius) > 30.0, "at {:?}", s.position);
    let place = s.position;
    fly(&craft, &land, &mut s, 1.0, |_| climb(1.0), |_, _| {});
    assert_eq!(s.position, place, "a wreck does not fly");
}

#[test]
fn braking_near_the_ground_keeps_the_tail_up() {
    let (craft, land) = (craft(), land());
    for height in [1.0, 2.0, 5.0, 12.0] {
        for v in [6.0, 15.0, 30.0] {
            let mut s = above(&craft, height, v);
            fly(&craft, &land, &mut s, 30.0, |_| Wish::HOVER, |_, _| {});
            assert!(s.crash.is_none() && s.velocity.length() < 0.3, "at {height} m from {v} m/s: {:?} with {:.1} m/s", s.crash, s.velocity.length());
        }
    }
}

#[test]
fn engines_have_to_run_up_before_it_lifts_off() {
    let (craft, land) = (craft(), land());
    let mut s = State::landed(&craft, &land, 0.0, 0.0, DQuat::IDENTITY);
    let place = s.position;
    fly(&craft, &land, &mut s, 5.0, |_| Wish { climb: 1.0, engines: false, ..Wish::HOVER }, |_, s| assert!(s.on_ground && s.rotor == 0.0));
    let mut off = None;
    fly(&craft, &land, &mut s, 15.0, |_| climb(1.0), |t, s| off = off.or((!s.on_ground).then_some(t)));
    assert!(off.is_some_and(|t| (3.0..9.0).contains(&t)), "{off:?}");
    assert!(s.crash.is_none() && s.position.y > place.y + 20.0);
}

#[test]
fn a_retractable_gear_folds_in_the_air_and_not_under_the_helicopter() {
    let mut spec = spec();
    spec.gear = Some(Duration(4.0));
    let (craft, land) = (Helicopter::solve(spec).unwrap(), land());
    let up = |climb: f64| Wish { climb, gear: false, ..Wish::HOVER };
    let mut s = State::landed(&craft, &land, 0.0, 0.0, DQuat::IDENTITY);
    fly(&craft, &land, &mut s, 6.0, |_| up(0.0), |_, s| assert!(s.on_ground && s.gear == 1.0));
    fly(&craft, &land, &mut s, 12.0, |_| up(1.0), |_, _| {});
    assert!(!s.on_ground && s.gear == 0.0);
    // Without wheels the hull lies on the ground, and the helicopter can leave again.
    fly(&craft, &land, &mut s, 30.0, |_| up(-1.0), |_, _| {});
    let lying = s.position.y - 20.0;
    assert!(s.on_ground && s.crash.is_none() && lying < craft.spec.center.y - 0.4, "center at {lying:.2} m");
    fly(&craft, &land, &mut s, 5.0, |_| climb(1.0), |_, _| {});
    fly(&craft, &land, &mut s, 40.0, |_| climb(-1.0), |_, _| {});
    assert!(s.on_ground && s.crash.is_none() && s.gear == 1.0 && (s.position.y - 20.0 - craft.spec.center.y).abs() < 0.02);
    // The gear brakes a fast flight.
    let speeds = [false, true].map(|gear| {
        let mut s = flying(&craft, 200.0, 80.0);
        fly(&craft, &land, &mut s, 60.0, |s| Wish { gear, turn: 0.1, climb: 0.5 * (s.position.y < 200.0) as u8 as f64, ..speed(1.0, 0.0) }, |_, _| {});
        s.velocity.with_y(0.0).length()
    });
    assert!(speeds[1] < 0.96 * speeds[0], "{speeds:?}");
}

#[test]
fn definitions_that_cannot_fly_are_refused() {
    let mistake = |change: fn(&mut Spec)| {
        let mut spec = spec();
        change(&mut spec);
        Helicopter::solve(spec).unwrap_err().to_string()
    };
    assert!(mistake(|s| s.ceiling = Length(500.0)).contains("ceiling is too low"));
    assert!(mistake(|s| s.max_speed = Speed(10.0)).contains("flies faster than 54km/h"));
    assert!(mistake(|s| s.rotor.at.y = 1.0).contains("rotor must be above"));
    assert!(mistake(|s| s.contacts[2] = DVec3::new(3.0, 0.0, 4.35)).contains("do not lie on one line"));
    assert!(mistake(|s| s.center.z = 1.0).contains("between the contacts"));
}
