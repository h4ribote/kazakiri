//! A radar vehicle in the hands of a player who is jammed and hunted by missiles that home on radars, and the seat of the jammer.

use super::*;
use kazakiri_sim::event::Refusal;

const SKY: &str = "
name = 'Noise'
order = 906
map = 'extra:field'
player = 'PLAYER'
[sides.blue]
name = 'Blue'
color = '#4f9dff'
enemies = ['red']
[sides.red]
name = 'Red'
color = '#ff5a4f'
enemies = ['blue']
[units.radar]
unit = 'std:sam_radar'
side = 'blue'
start = { at = [0, 0] }
set_up = true
[units.jammer]
unit = 'std:red_jammer'
side = 'red'
start = { at = [0, 42000], altitude = '7000m', heading = '180deg', speed = '200m/s' }
orders = { attack = ['radar'], switches = { jammer_s = true, jammer_x = true } }
[units.escort]
unit = 'std:jammer'
side = 'blue'
start = { at = [-9000, -50000], altitude = '7000m', heading = '0deg', speed = '190m/s' }
";

const FIELD: &str = "name = 'Field'\nsize = '120km'\nlayers.field = { type = 'plateau', at = [0, 0], radius = '6km', height = '20m', blend = '800m' }";

fn game(player: &str) -> (tempfile::TempDir, Game) {
    let folder = packs(&[("maps/field.toml", FIELD), ("missions/noise.toml", &SKY.replace("PLAYER", player))]);
    let mut game = Game::new(folder.path());
    game.fly("extra:noise");
    (folder, game)
}

/// Whether a missile of the red jammer is on its way.
fn is_hunted(game: &Game) -> bool {
    game.get::<Session>().world.units().iter().any(|u| u.alive() && u.kind.id.0 == "std:red_owl")
}

#[test]
fn a_player_saves_the_radar_by_switching_it_off() {
    for hides in [false, true] {
        let (_folder, mut game) = game("radar");
        game.wait("the noise", 20.0, |g| g.shows("JAMMED FROM"));
        game.wait("the launch", 40.0, |g| is_hunted(g));
        game.wait("the warning", 60.0, |g| g.shows("R: RADAR OFF"));
        if hides {
            game.press(KeyCode::KeyR);
            game.run(5);
            assert!(game.shows("RADAR SILENT") && !game.shows("R: RADAR OFF") && !game.shows("JAMMED FROM"));
        }
        game.wait("the end of the missiles", 200.0, |g| !is_hunted(g));
        game.run(30);
        assert_eq!(game.get::<Session>().world.find("radar").is_some_and(|u| u.alive()), hides);
    }
}

#[test]
fn a_pilot_is_told_of_noise_in_the_cockpit_too() {
    let fighter = SKY.replace("PLAYER", "escort").replace("std:jammer", "std:interceptor").replace("[-9000, -50000]", "[0, -20000]");
    let folder = packs(&[("maps/field.toml", FIELD), ("missions/noise.toml", &fighter)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:noise");
    game.wait("the noise", 20.0, |g| g.shows("JAMMED FROM"));
    game.press(KeyCode::KeyV);
    game.until("the noise in the cockpit", 5, |g| g.shows("JAMMED FROM"));
    assert!(game.get::<View>().has_instruments(game.get::<Session>()));
}

#[test]
fn a_jammer_switches_all_pods_and_shows_its_sector() {
    let (_folder, mut game) = game("escort");
    let works = |game: &Game| ["jammer_s", "jammer_x"].map(|j| game.equipment(j).works());
    assert_eq!(works(&game), [false, false]);
    game.press(KeyCode::KeyJ);
    game.press(KeyCode::Tab);
    game.run(20);
    assert!(works(&game) == [true, true] && game.shows("JAMMED SECTOR"));
    // Nobody on the ground there transmits, so that the missile has no target.
    let owl = game.unit().kind.component("owl").unwrap();
    assert_eq!(game.get::<Session>().world.can_launch(game.unit().id, owl), Err(Refusal::NoTarget));
    game.press(KeyCode::KeyJ);
    game.run(20);
    assert!(works(&game) == [false, false] && !game.shows("JAMMED SECTOR"));
}
