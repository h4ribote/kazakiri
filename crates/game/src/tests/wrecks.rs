//! Ships that sink are seen from under water until they lie on the ground.

use super::*;
use crate::view::Subject;
use crate::wrecks::Wreck;

const HUNT: &str = "
name = 'Hunt'
order = 905
map = 'std:archipelago'
player = 'own'
[sides.blue]
name = 'Blue'
color = '#4f9dff'
[sides.red]
name = 'Red'
color = '#ff5a4f'
[units.own]
unit = 'std:submarine'
side = 'blue'
start = { at = [-20100, -20100], heading = '45deg' }
[units.hunter]
unit = 'std:patrol_boat'
side = 'blue'
start = { at = [-20000, -20800], heading = '0deg' }
orders = { attack = ['hulk'] }
[units.hulk]
unit = 'extra:hulk'
side = 'red'
start = { at = [-20000, -20000], heading = '110deg' }
[objectives.sink]
text = 'Sink it'
[triggers.sunk]
when = { destroyed = ['hulk'] }
do = [{ complete = 'sink' }]
";

#[test]
fn a_ship_that_the_simulation_forgets_stays_in_the_picture_under_water() {
    // A freighter that is easy to destroy and leaves soon.
    let hulk = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std/units/freighter.toml")).unwrap();
    let weak = |l| match l {
        l if str::starts_with(l, "health") => "health = 1",
        l if l.starts_with("sinks_in") => "sinks_in = '3s'",
        l => l,
    };
    let folder = packs(&[("units/hulk.toml", &hulk.lines().map(weak).collect::<Vec<_>>().join("\n")), ("missions/hunt.toml", HUNT)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:hunt");
    // Whether each wreck is visible, and its height.
    let shown = |game: &mut Game| {
        let world = game.0.world_mut();
        world.query_filtered::<(&Visibility, &Transform), With<Wreck>>().iter(world).map(|(v, t)| (*v != Visibility::Hidden, t.translation.y)).collect::<Vec<_>>()
    };
    for _ in 0..60 * 120 {
        if game.get::<Session>().world.find("hulk").is_none() {
            break;
        }
        assert!(shown(&mut game).is_empty());
        game.run(1);
    }
    game.run(2);
    assert_eq!(shown(&mut game).iter().map(|w| w.0).collect::<Vec<_>>(), [false], "nobody sees it from above");
    game.0.world_mut().resource_mut::<View>().subject = Subject::Place { eye: DVec3::new(-20_050.0, -15.0, 20_050.0), turn: DQuat::IDENTITY };
    game.run(2);
    let first = shown(&mut game);
    game.run(60);
    let later = shown(&mut game);
    assert!(first[0].0 && later[0].0 && later[0].1 < first[0].1 - 1.0, "it sinks from {first:?} to {later:?}");
}
