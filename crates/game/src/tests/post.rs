//! A crew that stays where it is, led with the keys and the mouse.

use super::*;

impl Game {
    /// Goes to the next seats until a unit is reached.
    pub(super) fn sit(&mut self, name: &str) {
        for _ in 0..20 {
            if self.unit().name == name {
                return;
            }
            self.press(KeyCode::KeyN);
            self.run(5);
        }
        panic!("the mission has no seat {name}");
    }
}

#[test]
fn keys_lead_an_anti_aircraft_team_through_its_lesson() {
    let mut game = Game::standard();
    game.fly("std:practice");
    game.sit("merlin");
    game.until("the lesson", 5, |g| g.tells("guards the sky"));
    assert!(game.shows("POST") && game.shows("get aboard a carrier") && !game.shows("km/h") && !game.shows("brake"));
    let count = game.equipment("kite").count;
    game.run(240);
    assert_eq!(game.equipment("kite").count, count, "the crew leaves the weapon to the player");

    // The tubes follow the target by themselves.
    let mut tries = 0;
    game.until("the target", 60, |g| g.get::<Session>().world.known(g.unit().id).iter().any(|c| c.hostile));
    while game.unit().target.is_none() && tries < 5 {
        game.press(KeyCode::KeyT);
        tries += 1;
    }
    game.until("the tubes to turn", 10, |g| g.shows("READY TO LAUNCH"));
    game.press(KeyCode::Space);
    game.run(5);
    assert_eq!(game.equipment("kite").count, count - 1);
    game.until("the hit", 30, |g| g.has_done("target"));
    assert!(game.tells("Carriers bring this team anywhere"));
}

#[test]
fn a_team_gets_aboard_a_carrier_that_the_player_can_lead() {
    let folder = packs(&[("missions/lift.toml", "name = 'Lift'\norder = 905\nmap = 'std:kalvessa'\nplayer = 'team'\n[sides.blue]\nname = 'Blue'\ncolor = '#4f9dff'\nenemies = []\n[units.team]\nunit = 'std:red_team_kite'\nside = 'blue'\nstart = { at = [430, -4860], heading = '90deg' }\n[units.van]\nunit = 'std:apc'\nside = 'blue'\nname = 'Van'\nplayable = true\nstart = { at = [446, -4860], heading = '90deg' }\n")]);
    let mut game = Game::new(folder.path());
    game.fly("extra:lift");
    assert!(game.unit().name == "team" && game.shows("Van"));
    game.press(KeyCode::KeyF);
    game.until("the crew to be aboard", 40, |g| g.unit().name == "van");
    assert!(game.unit().cargo.len() == 1 && game.shows("km/h"));
}
