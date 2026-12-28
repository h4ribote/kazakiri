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
    /// Sonar on the cable of a helicopter, and that it goes down or comes up, before the depth at which it is.
    Dipped,
    Lowers,
    Raises,
    /// How to find the place of something that is heard, from a ship and from a helicopter.
    TurnToFind,
    PingToFind,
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
            Hearing::Dipped => ["吊下ソナー", "DIPPED SONAR"],
            Hearing::Lowers => ["下ろしている", "GOES DOWN"],
            Hearing::Raises => ["巻き上げ中", "COMES UP"],
            Hearing::PingToFind => ["音を捉えた。線の方向に離して別のブイを落とすか、水中に下ろしたソナーの P の探信音で、場所が分かる", "SOUND HEARD   Another buoy off the line, or a ping (P) of the lowered sonar finds its place"],
            Hearing::TurnToFind => ["音を捉えた。線を横切って進み、反対へ大きく折り返すと、距離が分かる", "SOUND HEARD   Go across the line and turn back to find its distance"],
            Hearing::Pinged => ["探信音を受けた", "PINGED FROM"],
        })
    }

    /// Greatest height in metres and highest speed in knots at which something works.
    pub fn limits(&self, height: Option<f64>, knots: Option<f64>) -> String {
        let height = height.map(|h| format!("{h:.0} m"));
        let knots = knots.map(|v| format!("{v:.0} kt"));
        match (height, knots) {
            (Some(h), Some(v)) => self.pick(["{h} 以下、{v} 以下", "below {h} and {v}"]).replace("{h}", &h).replace("{v}", &v),
            (one, other) => self.pick(["{one} 以下", "below {one}"]).replace("{one}", &one.or(other).unwrap_or_default()),
        }
    }

    /// Distance that is only roughly known.
    pub fn about(&self, distance: &str) -> String {
        format!("{} {distance}", self.pick(["約", "about"]))
    }

    /// Name of a source of sound, whose class the crew may not know yet.
    pub fn source(&self, class: Option<Class>) -> &'static str {
        class.map_or_else(|| self.pick(["不明", "UNKNOWN"]), |c| self.class(c))
    }

    /// Name of a ship that makes a lot of noise.
    pub fn loud_ship(&self) -> &'static str {
        self.pick(["大きな音の艦船", "LOUD SHIP"])
    }
}
