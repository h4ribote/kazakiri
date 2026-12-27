//! Sound in the water: how loud units are, how far they are heard, and what hinders it.
//!
//! The strength of a sound is its loudness relative to the least that a listener notices. It falls with the square of the distance.

pub mod trace;

use glam::DVec3;
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::smooth;

/// Share of its reach that a listener keeps through the layer between warm and cold water.
const THROUGH_LAYER: f64 = 0.3;
/// Thickness of that layer in metres, within which a boat leaves one side and gets to the other.
const LAYER_THICKNESS: f64 = 10.0;
/// Share of its reach that a listener keeps in shallow water, whose bottom and surface swallow the sound, and the depths in metres at which water counts as shallow and as deep.
const IN_SHALLOWS: f64 = 0.7;
const SHALLOW: [f64; 2] = [60.0, 100.0];
/// Side in square metres that the range of a ping refers to.
const USUAL_SIDE: f64 = 500.0;
/// Smallest share of its usual error that the direction of a loud sound has.
const LEAST_ERROR: f64 = 0.2;

/// Noise of a unit at a share of its highest speed. The screws are heard more and more above the machines.
pub fn noise(quiet: f64, full: f64, share: f64) -> f64 {
    quiet + (full - quiet) * share.abs().min(1.0).powi(3)
}

/// Distance at which a listener hears the noise 1, given that at rest, the own speed that halves it and the present speed. The own noise and the water that rushes past deafen a listener.
pub fn reach(range: f64, deaf_at: f64, speed: f64) -> f64 {
    range / (1.0 + (speed / deaf_at).powi(2))
}

/// Strength of a noise at a distance; it is just heard at 1.
pub fn strength(noise: f64, reach: f64, distance: f64) -> f64 {
    noise * (reach / distance.max(1.0)).powi(2)
}

/// Distance at which a source of the given noise would have a strength.
pub fn distance(noise: f64, reach: f64, strength: f64) -> f64 {
    reach * (noise / strength).sqrt()
}

/// Standard deviation of the direction of a sound, given that at the limit of hearing.
pub fn error(usual: f64, strength: f64) -> f64 {
    usual * strength.max(1.0).sqrt().recip().max(LEAST_ERROR)
}

/// Distance at which a ping finds something whose side has an area in square metres. The sound goes there and back, so that a side has to be sixteen times larger to be found twice as far away.
pub fn echo_reach(ping: f64, side: f64) -> f64 {
    ping * (side / USUAL_SIDE).powf(0.25)
}

/// Share of its reach that a listener has for a source at another place: less through the layer, whose depth is given if there is one, and in shallow water, and nothing behind land.
pub fn passage(terrain: &Terrain, layer: Option<f64>, a: DVec3, b: DVec3) -> f64 {
    let below = |p: DVec3| layer.map_or(0.0, |depth| smooth((-p.y - depth) / LAYER_THICKNESS + 0.5));
    let water = |p: DVec3| -terrain.ground(p.x, p.z);
    let shallow = smooth((SHALLOW[1] - water(a).min(water(b))) / (SHALLOW[1] - SHALLOW[0]));
    let open = THROUGH_LAYER.powf((below(a) - below(b)).abs()) * IN_SHALLOWS.powf(shallow);
    if terrain.blocks(a, b) { 0.0 } else { open }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOT: f64 = 0.514_444;

    #[test]
    fn speed_makes_noise_and_deafens() {
        let boat = |knots: f64| noise(1.0, 60.0, knots / 30.0);
        assert_eq!((boat(0.0), boat(30.0), boat(45.0)), (1.0, 60.0, 60.0));
        assert!(boat(6.0) < 1.6 && boat(15.0) > 8.0, "{} and {}", boat(6.0), boat(15.0));
        assert_eq!(noise(1.0, 60.0, -0.5), noise(1.0, 60.0, 0.5), "going astern is as loud");
        let ear = |knots: f64| reach(5000.0, 16.0 * KNOT, knots * KNOT);
        assert_eq!(ear(0.0), 5000.0);
        assert!((ear(16.0) - 2500.0).abs() < 1e-6 && ear(25.0) < 1500.0);
    }

    #[test]
    fn a_creeping_boat_hears_a_hunter_long_before_it_is_heard() {
        let (boat, hunter) = (noise(1.0, 60.0, 6.0 / 30.0), noise(10.0, 150.0, 12.0 / 27.0));
        let hears = |noise: f64, reach: f64| distance(noise, reach, 1.0);
        let (from_hunter, from_boat) = (hears(boat, reach(5000.0, 16.0, 12.0)), hears(hunter, reach(4000.0, 12.0, 6.0)));
        assert!((3500.0..4500.0).contains(&from_hunter) && from_boat > 3.0 * from_hunter, "{from_hunter:.0} m and {from_boat:.0} m");
        // At 20 kt the advantage is gone.
        let loud = hears(noise(1.0, 60.0, 20.0 / 30.0), reach(5000.0, 16.0, 12.0));
        let deaf = hears(hunter, reach(4000.0, 12.0, 20.0));
        assert!(loud > 1.5 * deaf, "{loud:.0} m and {deaf:.0} m");
    }

    #[test]
    fn strength_and_distance_belong_together() {
        let s = strength(20.0, 3000.0, 7000.0);
        assert!((distance(20.0, 3000.0, s) - 7000.0).abs() < 1e-6);
        assert_eq!(strength(1.0, 3000.0, 3000.0), 1.0);
        assert_eq!([0.5, 1.0, 4.0, 1e6].map(|s| error(2.0, s)), [2.0, 2.0, 1.0, 2.0 * LEAST_ERROR]);
    }

    #[test]
    fn small_things_are_found_only_nearby() {
        assert_eq!(echo_reach(4000.0, 500.0), 4000.0);
        assert!((echo_reach(4000.0, 500.0 / 16.0) - 2000.0).abs() < 1e-6);
        assert!((700.0..1000.0).contains(&echo_reach(4000.0, 1.0)));
    }

    #[test]
    fn layer_shallows_and_land_hinder_sound() {
        let sea = |layer: Option<f64>, a: f64, b: f64| passage(&Terrain::sea(), layer, DVec3::new(0.0, a, 0.0), DVec3::new(5000.0, b, 0.0));
        let open = sea(None, -10.0, -10.0);
        assert!((open - IN_SHALLOWS).abs() < 1e-9, "the usual sea is shallow: {open}");
        assert_eq!(sea(Some(25.0), -5.0, -10.0), open);
        assert_eq!(sea(Some(25.0), -35.0, -40.0), open);
        assert!((sea(Some(25.0), -5.0, -40.0) - open * THROUGH_LAYER).abs() < 1e-9);
        let half = sea(Some(25.0), -5.0, -25.0);
        assert!(half < 0.7 * open && half > 1.5 * open * THROUGH_LAYER, "{half} in the middle of the layer");

        let library = kazakiri_testing::library();
        let terrain = Terrain::new(&library.maps[&"test:archipelago".into()], &library).unwrap();
        let place = |east: f64, north: f64, depth: f64| DVec3::new(east, -depth, -north);
        // The main island lies between the first two places, and nothing between the other two.
        let (west, east, south) = (place(-5000.0, 0.0, 20.0), place(18_000.0, 0.0, 20.0), place(-5000.0, -8000.0, 20.0));
        assert!([west, east, south].iter().all(|p| terrain.ground(p.x, p.z) < -25.0));
        assert_eq!(passage(&terrain, None, west, east), 0.0);
        assert!(passage(&terrain, None, west, south) > 0.5);
        assert_eq!(passage(&terrain, None, west, south), passage(&terrain, None, south, west), "both ends hear each other equally well");
    }
}
