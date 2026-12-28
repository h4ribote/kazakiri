//! Texts about what is heard in the water.

use super::Words;
use kazakiri_data::unit::Class;

/// Texts that the display of the sonars shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hearing {
    /// Sonar on a cable, and what keeps it from hearing or that it hears.
    Towed,
    TooFast,
    TooSlow,
    Listens,
    /// Sound that the unit sends out itself, and that it could do so now.
    Ping,
    Ready,
    /// Stands before the share of the hearing that is left at the present speed and the distance at which others hear the unit.
    Ears,
    /// How to find the place of something that is heard.
    TurnToFind,
    /// Stands before the direction from which a ping came.
    Pinged,
}

impl Words {
    pub fn hearing(&self, text: Hearing) -> &'static str {
        self.pick(match text {
            Hearing::Towed => ["曳航ソナー", "TOWED SONAR"],
            Hearing::TooFast => ["速すぎる", "TOO FAST"],
            Hearing::TooSlow => ["遅すぎる", "TOO SLOW"],
            Hearing::Listens => ["聴音中", "LISTENS"],
            Hearing::Ping => ["探信音", "PING"],
            Hearing::Ready => ["発信可能", "READY"],
            Hearing::Ears => ["聴力  自艦の音", "HEARING  OWN NOISE"],
            Hearing::TurnToFind => ["音を捉えた。線を横切って進み、反対へ大きく折り返すと、距離が分かる", "SOUND HEARD   Go across the line and turn back to find its distance"],
            Hearing::Pinged => ["探信音を受けた", "PINGED FROM"],
        })
    }

    /// Distance that is only roughly known.
    pub fn about(&self, distance: &str) -> String {
        format!("{} {distance}", self.pick(["約", "about"]))
    }

    /// Name of a source of sound, whose class the crew may not know yet.
    pub fn source(&self, class: Option<Class>) -> &'static str {
        class.map_or_else(|| self.pick(["不明", "UNKNOWN"]), |c| self.class(c))
    }
}
