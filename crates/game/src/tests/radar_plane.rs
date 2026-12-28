//! A radar plane whose crew is told by keys where to fly, and the large map as the screen of its radar.

use super::*;
use kazakiri_sim::Way;

const WATCH: &str = "
name = 'Watch'
order = 904
map = 'std:lowlands'
player = 'eye'
[sides.blue]
name = 'Blue'
color = '#4f9dff'
enemies = ['red']
[sides.red]
name = 'Red'
color = '#ff5a4f'
enemies = ['blue']
[units.eye]
unit = 'std:radar_plane'
side = 'blue'
start = { at = [-12000, 0], altitude = '6000m', heading = '0deg', speed = '180m/s' }
orders = { orbit = 'station' }
[units.guest]
unit = 'std:red_radar_plane'
side = 'blue'
start = { at = [-12000, 9000], altitude = '6000m', heading = '0deg', speed = '140m/s' }
orders = { orbit = 'station' }
playable = true
[units.foe]
unit = 'std:interceptor'
side = 'red'
start = { at = [30000, 0], altitude = '7000m', heading = '270deg', speed = '240m/s' }
orders = { route = 'west', hold_fire = true }
[zones.station]
at = [-14000, 4000]
radius = '9km'
[routes.west]
points = [[-60000, 0]]
speed = '240m/s'
altitude = '7000m'
";

fn way(game: &Game) -> Way {
    game.get::<Hands>().course.expect("the crew has an order").way
}

#[test]
fn a_radar_plane_is_led_from_the_map() {
    let folder = packs(&[("missions/watch.toml", WATCH)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:watch");
    // It goes on with its order while the player only watches.
    let Way::Around { center, .. } = way(&game) else { panic!("it leaves its station") };
    assert_eq!(center, DVec2::new(-14_000.0, -4000.0));
    game.press(KeyCode::Tab);
    game.wait("the first turns of the dish", 30.0, |g| g.time() > 25.0);
    game.run(2);
    assert!(game.shows("BLIND BELOW") && game.shows("ENEMY AIRCRAFT 1") && !game.shows("SEES FIGHTERS"));
    // The map grows beyond the land, up to the end of what the radar sees.
    game.lean(KeyCode::PageDown, 120);
    assert!(game.shows("SEES FIGHTERS") && !game.shows("SEES 100 m HIGH"));
    assert!(matches!(way(&game), Way::Around { .. }) && game.unit().alive());

    // The cursor on the contact tells its height, speed and course, and the button chooses it.
    let to = game.named("foe").position - game.unit().position;
    game.press(KeyCode::Home);
    game.0.world_mut().resource_mut::<Atlas>().look(DVec2::new(to.x, to.z), 1.0);
    game.run(1);
    assert!(game.shows("AIRCRAFT\n") && game.shows(" kt  "));
    game.press(KeyCode::Enter);
    game.run(1);
    assert!(game.unit().target.is_some());

    // The crew leaves its station and circles where the cursor stands, and flies straight on when it is told again.
    let place = game.get::<Atlas>().point();
    game.press(KeyCode::KeyB);
    assert!(matches!(way(&game), Way::Around { center, .. } if center.distance(place) < 1.0));
    game.press(KeyCode::KeyB);
    assert!(matches!(way(&game), Way::Heading(_)));
    // One touch of a key is enough for a long climb.
    game.lean(KeyCode::ShiftLeft, 60);
    let wanted = game.get::<Hands>().course.unwrap().altitude;
    assert!(wanted > 6500.0);
    game.wait("the climb", 200.0, |g| (g.unit().position.y - wanted).abs() < 30.0);

    // Without its radar the screen is empty.
    game.press(KeyCode::KeyR);
    game.run(2);
    assert!(game.shows("RADAR OFF") && !game.shows("SEES FIGHTERS"));
    game.press(KeyCode::KeyR);
    game.run(2);
    assert!(game.shows("SEES FIGHTERS"));

    // Both antennas of the red plane go on and off together.
    game.press(KeyCode::KeyN);
    game.run(3);
    assert_eq!(game.unit().kind.id.0, "std:red_radar_plane");
    assert!(matches!(way(&game), Way::Around { .. }) && game.shows("BLIND"));
    game.press(KeyCode::KeyR);
    game.run(2);
    assert!(game.shows("RADAR OFF") && !game.shows("BLIND") && ["radar_l", "radar_r", "sea_radar"].iter().all(|r| !game.equipment(r).works()));
}
