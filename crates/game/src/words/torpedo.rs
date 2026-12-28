//! Texts about torpedoes on their way.

use super::Words;

/// Texts that the display of torpedoes shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Running {
    /// Stands before the number of an own torpedo.
    Torpedo,
    /// What leads it: its own sonar, the wire, or only the place that was known at the release.
    Homes,
    Wired,
    Alone,
    /// Stands before the direction and the distance of a hostile one.
    Alarm,
    /// How the player gives the next one something to run to.
    NoQuarry,
}

impl Words {
    pub fn running(&self, text: Running) -> &'static str {
        self.pick(match text {
            Running::Torpedo => ["魚雷", "TORPEDO"],
            Running::Homes => ["目標を追尾中", "HOMING"],
            Running::Wired => ["有線誘導", "ON WIRE"],
            Running::Alone => ["自分で捜索", "SEARCHES ALONE"],
            Running::Alarm => ["魚雷接近", "TORPEDO"],
            Running::NoQuarry => ["T で目標か音を、Tab の地図で場所を選ぶ", "CHOOSE A CONTACT OR SOUND (T) OR A PLACE (TAB)"],
        })
    }
}
