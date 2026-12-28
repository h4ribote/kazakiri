//! Radar planes: what they see and what not, and who learns of it.

mod support;

use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{STEP, UnitId, World};
use support::*;

/// Sea with a wide plain in the west, and a runway as long as the shortest one from which a radar plane starts in the pack.
const PLAIN: &str = "name = 'Plain'\nsize = '230km'\nlayers.plain = { type = 'plateau', at = [-60000, 0], radius = '50km', height = '30m', blend = '500m' }\nairfields.home = { name = 'Home', at = [-60000, 0], heading = '90deg', length = '2400m', elevation = '30m' }";

/// Radar plane that flies north at 8 km above the shore, where it begins at [0, 0].
fn plane(kind: &str) -> String {
    format!("[units.plane]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = [0, 0], altitude = '8000m', heading = '0deg', speed = '160m/s' }}\norders = {{ route = 'north' }}\n[routes.north]\npoints = [[0, 900000]]\nspeed = '160m/s'\naltitude = '8000m'\n")
}

struct Sky {
    w: World,
    flyers: Vec<UnitId>,
}

impl Sky {
    /// Flyers without a pilot have a place, given in metres to the east, up and to the south, and a velocity.
    fn new(units: &str, flyers: &[(DVec3, DVec3)]) -> Sky {
        let mut library = library();
        add_map(&mut library, "test:plain", PLAIN);
        add_unit(&mut library, "test:flyer", "name = 'Flyer'\nclass = 'aircraft'\nhealth = 60\nsize = '12m'\nsignature = { front = '5m2', side = '5m2', rear = '5m2' }\nmotion = { type = 'fixed' }");
        let text: String = (0..flyers.len()).map(|i| format!("[units.flyer_{i}]\nunit = 'test:flyer'\nside = 'red'\nstart = {{ at = [-60000, {}] }}\n", 5000 + 100 * i)).collect();
        let mut w = try_world(library, "test:plain", &format!("{units}{text}"), 1).unwrap_or_else(|e| panic!("{e}"));
        let ids: Vec<UnitId> = (0..flyers.len()).map(|i| id(&w, &format!("flyer_{i}"))).collect();
        ids.iter().zip(flyers).for_each(|(id, (at, velocity))| put(&mut w, *id, *at, *velocity));
        Sky { w, flyers: ids }
    }

    fn fly(&mut self, seconds: f64) {
        let flyers = self.flyers.clone();
        run(&mut self.w, seconds, |w| {
            for id in &flyers {
                let u = w.get(*id).unwrap();
                let (at, velocity) = (u.position + u.velocity * STEP, u.velocity);
                put(w, *id, at, velocity);
            }
        });
    }

    /// Which flyers a unit knows, told by the places of its contacts.
    fn knows(&self, name: &str) -> Vec<usize> {
        let (now, unit) = (self.w.time(), id(&self.w, name));
        let near = |id: &UnitId| self.w.known(unit).iter().any(|c| c.hostile && c.at(now).distance(self.w.get(*id).unwrap().position) < 4000.0);
        self.flyers.iter().enumerate().filter(|(_, id)| near(id)).map(|(i, _)| i).collect()
    }
}

/// Flyer over the sea in the east, with a distance from the plane, a height and a velocity toward the plane.
fn east(distance: f64, height: f64, speed: f64) -> (DVec3, DVec3) {
    (DVec3::new(distance, height, 0.0), DVec3::NEG_X * speed)
}

#[test]
fn a_radar_plane_sees_below_the_horizon_of_radars_on_the_ground() {
    let ground = "[units.truck]\nunit = 'std:radar_truck'\nside = 'blue'\nstart = { at = [-20000, 0] }\n[units.far_truck]\nunit = 'std:truck'\nside = 'blue'\nstart = { at = [-15000, 0] }\n";
    // The radar truck reaches to the second flyer, but the earth hides it.
    let flyers = [east(120_000.0, 60.0, 200.0), east(44_000.0, 40.0, 200.0)];
    let mut alone = Sky::new(ground, &flyers);
    alone.fly(25.0);
    assert_eq!((alone.knows("truck"), alone.knows("far_truck")), (vec![], vec![]));
    let mut led = Sky::new(&format!("{}{ground}", plane("std:radar_plane")), &flyers);
    led.fly(25.0);
    assert_eq!((led.knows("plane"), led.knows("truck"), led.knows("far_truck")), (vec![0, 1], vec![0, 1], vec![0, 1]), "it shares everything with the net");
}

#[test]
fn a_radar_plane_does_not_see_everything() {
    let west = |distance: f64, height: f64| (DVec3::new(-distance, height, 0.0), DVec3::X * 200.0);
    // Beside the plane on the same course, a flyer comes no nearer.
    let across = (DVec3::new(90_000.0, 3000.0, 0.0), DVec3::NEG_Z * 160.0);
    // Over the sea, low over land, high over land, near and low over land, slow, across the line of sight, and right below.
    let flyers = [east(90_000.0, 80.0, 200.0), west(90_000.0, 110.0), west(90_000.0, 5000.0), west(35_000.0, 110.0), east(80_000.0, 3000.0, 6.0), across, (DVec3::new(2000.0, 500.0, 0.0), DVec3::NEG_Z * 160.0)];
    let mut sky = Sky::new(&plane("std:radar_plane"), &flyers);
    sky.fly(21.0);
    assert_eq!(sky.knows("plane"), [0, 2, 3]);
}

#[test]
fn the_red_radar_plane_is_blind_ahead_and_behind() {
    let around = |degrees: f64| {
        let way = DVec3::new(degrees.to_radians().sin(), 0.0, -degrees.to_radians().cos());
        (way * 60_000.0 + DVec3::Y * 4000.0, way * -200.0 + DVec3::NEG_Z * 160.0)
    };
    let flyers = [0.0, 20.0, 40.0, 90.0, 140.0, 160.0, 180.0, 200.0, 220.0, 270.0, 320.0, 340.0].map(around);
    let mut sky = Sky::new(&plane("std:red_radar_plane"), &flyers);
    sky.fly(17.0);
    assert_eq!(sky.knows("plane"), [2, 3, 4, 8, 9, 10]);
}

#[test]
fn red_units_see_far_only_while_somebody_leads_them() {
    // The frigate hears the plane, but the plane does not hear the frigate, and two frigates still share what they see themselves.
    let frigates = "[units.near]\nunit = 'std:red_frigate'\nside = 'blue'\nstart = { at = [20000, 60000] }\norders = { hold_fire = true }\n[units.other]\nunit = 'std:red_frigate'\nside = 'blue'\nstart = { at = [24000, 60000] }\norders = { hold_fire = true }\n";
    let flyers = [east(100_000.0, 80.0, 200.0), (DVec3::new(34_000.0, 2000.0, -60_000.0), DVec3::NEG_X * 200.0)];
    let mut sky = Sky::new(&format!("{}{frigates}", plane("std:red_radar_plane")), &flyers);
    // The second flyer lies behind the plane, which does not see it, and near the frigates.
    let behind = sky.flyers[1];
    put(&mut sky.w, behind, DVec3::new(30_000.0, 2000.0, -56_000.0), DVec3::NEG_X * 150.0);
    sky.fly(12.0);
    assert_eq!((sky.knows("near"), sky.knows("other"), sky.knows("plane")), (vec![0, 1], vec![0, 1], vec![0]));
    // Without the plane only their own radars are left.
    let plane = id(&sky.w, "plane");
    for name in ["radar_l", "radar_r"] {
        let i = part(&sky.w, plane, name);
        sky.w.get_mut(plane).unwrap().equipment[i].working = false;
    }
    sky.fly(45.0);
    assert_eq!((sky.knows("near"), sky.knows("other")), (vec![1], vec![1]));
}

#[test]
fn radar_planes_lead_the_fighters_of_their_side() {
    let seen = |leader: &str, fighter: &str| {
        let own = format!("[units.fighter]\nunit = '{fighter}'\nside = 'blue'\nstart = {{ at = [-20000, 0], altitude = '5000m', heading = '270deg', speed = '230m/s' }}\norders = {{ hold_fire = true }}\n");
        let mut sky = Sky::new(&format!("{leader}{own}"), &[east(100_000.0, 3000.0, 200.0)]);
        sky.fly(20.0);
        sky.knows("fighter")
    };
    for (leader, fighter) in [("std:radar_plane", "std:interceptor"), ("std:red_radar_plane", "std:red_fighter")] {
        assert_eq!((seen(&plane(leader), fighter), seen("", fighter)), (vec![0], vec![]), "{fighter}");
    }
}

#[test]
fn radar_planes_start_from_their_runway_and_circle() {
    for kind in ["std:radar_plane", "std:red_radar_plane"] {
        let text = format!("[units.plane]\nunit = '{kind}'\nside = 'blue'\nstart = {{ runway = 'home' }}\norders = {{ orbit = 'station' }}\n[zones.station]\nat = [-30000, 30000]\nradius = '12km'\n");
        let mut sky = Sky::new(&text, &[]);
        let plane = id(&sky.w, "plane");
        let start = sky.w.get(plane).unwrap().position;
        let mut left = None;
        for second in 0..900 {
            sky.fly(1.0);
            let u = sky.w.get(plane).unwrap_or_else(|| panic!("{kind} is gone after {second} s"));
            assert!(u.alive(), "{kind} is lost after {second} s at {}", u.position);
            if left.is_none() && u.flies() {
                left = Some(start.distance(u.position));
            }
        }
        // The runway is 2400 m long, and the start leaves some of it behind.
        assert!(left.is_some_and(|way| way < 2150.0), "{kind} leaves the ground after {left:?} m");
        let at = sky.w.get(plane).unwrap().position;
        let off = (at - DVec3::new(-30_000.0, 0.0, -30_000.0)).with_y(0.0).length();
        assert!((off - 12_000.0).abs() < 1500.0 && at.y > 900.0, "{kind} flies {off:.0} m from the middle at {:.0} m", at.y);
    }
}
