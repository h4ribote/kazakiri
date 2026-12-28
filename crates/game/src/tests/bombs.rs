//! Bombs of an attacker: the mark, the countdown to the target, and the series while the key is held.

use super::*;

#[test]
fn bombs_fall_when_the_mark_reaches_the_target() {
    let mut game = Game::standard();
    game.fly("std:bomb_training");
    game.wait("the hulk in sight", 40.0, |g| crate::combat::known(g.get::<Session>(), g.unit()).any(|c| c.hostile && c.class == kazakiri_data::unit::Class::Ship));
    assert!(!game.shows("HOLD SPACE"), "the gun has no countdown");
    game.arm("bombs");
    game.press(KeyCode::KeyT);
    game.run(2);
    assert!(game.shows("Bomb  12") && game.shows("TARGET IN") && game.shows("HOLD SPACE"));

    // The key is held long before.
    let target = game.named("hulk").position;
    let ahead = |g: &Game| g.unit().position.z - target.z;
    assert!(ahead(&game) > 3000.0);
    game.hold(KeyCode::Space, ButtonState::Pressed);
    game.run(30);
    assert_eq!(game.equipment("bombs").count, 12, "they wait for the mark");
    game.wait("the first bomb", 60.0, |g| g.equipment("bombs").count < 12);
    assert!((1500.0..4500.0).contains(&ahead(&game)), "{:.0} m before the target", ahead(&game));
    game.wait("a series", 3.0, |g| g.equipment("bombs").count <= 6);
    game.hold(KeyCode::Space, ButtonState::Released);
    game.run(60);
    let left = game.equipment("bombs").count;
    assert!((4..=6).contains(&left), "{left} are left");
    game.run(60);
    assert_eq!(game.equipment("bombs").count, left);
    assert!(!game.equipment("bombs").trigger);

    // From near the ground the fuse of a plain bomb has no time.
    let (id, at) = (game.unit().id, DVec3::new(-13_600.0, 50.0, 40_000.0));
    game.0.world_mut().resource_mut::<Session>().world.put(id, at, DVec3::NEG_Z * 170.0);
    game.run(2);
    assert!(game.shows("TOO LOW FOR THE FUSE"));
}
