//! Displays of whole units in windows of several shapes and in both languages, and answers to keys that find nothing to do.

use super::*;
use crate::canvas::Canvas;
use crate::settings::Piloting;
use crate::view::Gaze;
use std::sync::Arc;

/// A unit at sea that belongs to the player.
const ALONE: &str = "
name = 'Alone'
map = 'std:archipelago'
player = 'own'
sides.blue = { name = 'Blue', color = '#4f9dff' }
units.own = { unit = 'UNIT', side = 'blue', start = { at = [-13000, -2700], heading = '10deg' PLACE } }
objectives.look = { text = 'Look' }
triggers.end = { when = { time = '3600s' }, do = [{ complete = 'look' }] }
";

impl Game {
    /// Moves the view up or down until its middle lies within a range of distances.
    pub(super) fn look_as_far_as(&mut self, metres: std::ops::Range<f64>) {
        self.until("the look", 20, |g| {
            let off = g.get::<Gaze>().0.distance(g.unit().position);
            if !metres.contains(&off) {
                g.shove(Vec2::Y * if off > metres.end { 0.6 } else { -0.6 });
            }
            metres.contains(&off)
        });
    }
}

#[test]
fn backgrounds_and_the_round_display_never_cover_each_other() {
    let seats = [("std:red_corvette", ""), ("std:submarine", ""), ("std:landing_ship", ""), ("std:helicopter_sea", ", altitude = '60m'")];
    let files = seats.map(|(unit, place)| (format!("missions/{}.toml", &unit[4..]), ALONE.replace("UNIT", unit).replace("PLACE", place)));
    let folder = packs(&files.each_ref().map(|(path, text)| (path.as_str(), text.as_str())));
    let mut game = Game::new(folder.path());
    game.0.world_mut().resource_mut::<Settings>().helicopter = Piloting::Stick;
    for (unit, _) in seats {
        game.fly(&format!("extra:{}", &unit[4..]));
        game.run(10);
        for (size, language, help) in [Vec2::new(1130.0, 850.0), Vec2::new(960.0, 540.0), Vec2::new(1680.0, 720.0)].into_iter().flat_map(|s| ["ja", "en"].into_iter().flat_map(move |l| [true, false].map(|h| (s, l, h)))) {
            game.speak(language);
            game.resize(size);
            game.0.world_mut().resource_mut::<Show>().help = help;
            game.run(2);
            let canvas = game.get::<Canvas>();
            let plates = canvas.backgrounds();
            let display = Rect::from_corners(canvas.size - Vec2::new(306.0, 254.0), canvas.size - Vec2::new(98.0, 46.0));
            assert!(plates.len() > 4 && plates.iter().all(|p| p.intersect(display).is_empty()), "{unit} at {size} in {language}: {plates:?} on {display:?}");
            for (i, a) in plates.iter().enumerate() {
                assert!(plates[i + 1..].iter().all(|b| a.intersect(*b).is_empty()), "{unit} at {size} in {language} with help {help}: {a:?} among {plates:?}");
            }
        }
        game.press(KeyCode::Escape);
        game.press(KeyCode::ArrowUp);
        game.press(KeyCode::Enter);
        game.wait_for(None);
    }
}

#[test]
fn the_lines_of_the_large_map_are_drawn_once_for_every_piece_of_the_land() {
    let mut game = Game::standard();
    game.fly("std:tank_training");
    assert!(game.get::<Canvas>().still().is_none());
    game.press(KeyCode::Tab);
    game.run(2);
    let lines = |game: &Game| game.get::<Canvas>().still().expect("the map shows the land").clone();
    let first = lines(&game);
    // Neither the units that move nor the cursor change the land.
    game.shove(Vec2::new(30.0, 10.0));
    game.run(60);
    assert!(Arc::ptr_eq(&lines(&game), &first));
    game.lean(KeyCode::PageUp, 10);
    let nearer = lines(&game);
    assert!(!Arc::ptr_eq(&nearer, &first), "another scale needs other lines");
    game.resize(Vec2::new(960.0, 540.0));
    let smaller = lines(&game);
    assert!(!Arc::ptr_eq(&smaller, &nearer), "and so does another window");
    game.run(5);
    assert!(Arc::ptr_eq(&lines(&game), &smaller));
    game.press(KeyCode::Tab);
    game.run(2);
    assert!(game.get::<Canvas>().still().is_none());
}

#[test]
fn the_words_about_the_catapult_leave_the_help_readable() {
    let mut game = Game::standard();
    game.fly("std:carrier_training");
    game.run(60);
    assert!(game.shows("Launch: F, hold Shift to 100 %") && !game.shows("Takeoff:"), "the last line belongs to a deck");
    for (size, language, words) in [(Vec2::new(1130.0, 850.0), "ja", "発艦位置"), (Vec2::new(1130.0, 850.0), "en", "READY TO LAUNCH"), (Vec2::new(960.0, 540.0), "ja", "発艦位置")] {
        game.speak(language);
        game.resize(size);
        assert!(game.get::<Show>().help);
        let canvas = game.get::<Canvas>();
        let place = canvas.background(words).expect("the text about the catapult");
        assert!(canvas.help_edge() > 200.0 && place.min.x >= canvas.help_edge(), "{place:?} beside the help up to {} at {size}", canvas.help_edge());
    }
}

#[test]
fn a_gun_tells_what_is_too_far_away_from_what_is_covered() {
    let folder = packs(&[("missions/alone.toml", &ALONE.replace("UNIT", "std:helicopter_sea").replace("PLACE", ", altitude = '60m'"))]);
    let mut game = Game::new(folder.path());
    game.fly("extra:alone");
    game.arm("gun");
    // Over open water nothing can lie in the way.
    for (metres, text) in [(300.0..800.0, "READY TO FIRE"), (3000.0..9000.0, "TOO FAR"), (20_000.0..40_000.0, "READY TO FIRE")] {
        game.look_as_far_as(metres.clone());
        game.run(60);
        assert!(game.shows(text) && !game.shows("NO CLEAR SHOT"), "\"{text}\" is missing at {metres:?} m");
    }
}

#[test]
fn keys_that_find_nothing_to_do_say_so() {
    let mut game = Game::standard();
    game.fly("std:training");
    game.run(30);
    assert!(game.unit().grounded());
    for (key, answer) in [(KeyCode::KeyL, "The aircraft has landed already"), (KeyCode::KeyT, "There is no target to choose"), (KeyCode::KeyY, "There is no target to choose")] {
        game.0.world_mut().resource_mut::<crate::hud::Radio>().forget();
        game.run(1);
        assert!(!game.shows(answer));
        game.press(key);
        game.run(2);
        assert!(game.shows(answer), "{key:?} says nothing");
    }

    let folder = trial_packs();
    let mission = "extends = 'extra:patrol'\nunits.tank.unit = 'std:apc'";
    std::fs::write(folder.path().join("extra/missions/empty.toml"), mission).unwrap();
    let mut game = Game::new(folder.path());
    game.fly("extra:empty");
    game.press(KeyCode::KeyK);
    game.run(2);
    assert!(game.shows("There is nobody around to load"));
}
