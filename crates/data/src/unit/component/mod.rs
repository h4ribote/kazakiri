//! Equipment of units. A component that sits on a mount of the model can be destroyed by a hit nearby.

mod datalink;
mod deck;
mod fire_control;
mod gun;
mod hold;
mod jammer;
mod launcher;
mod optic;
mod radar;
mod sonar;
mod supply;
mod turret;
mod warhead;
mod warning;
mod wire;

pub use datalink::{Datalink, LinkMode};
pub use deck::{Deck, DeckLanding, DeckObstacle, DeckRise, DeckStart};
pub use fire_control::FireControl;
pub use gun::Gun;
pub use hold::Hold;
pub use jammer::Jammer;
pub use launcher::{Launcher, Lob, UNLIMITED};
pub use optic::{Optic, OpticRole, Sense};
pub use radar::{Radar, RadarRole};
pub use sonar::{Dipped, Sonar, Towed};
pub use supply::{Goods, Supply};
pub use turret::Turret;
pub use warhead::Warhead;
pub use warning::Warning;
pub use wire::Wire;

use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Component {
    Radar(Radar),
    Optic(Optic),
    Sonar(Sonar),
    Jammer(Jammer),
    Warning(Warning),
    Datalink(Datalink),
    Launcher(Launcher),
    Gun(Gun),
    FireControl(FireControl),
    Hold(Hold),
    Supply(Supply),
    Deck(Deck),
    Warhead(Warhead),
    Wire(Wire),
}

impl Component {
    /// Mount that carries the component, or its first mount.
    pub fn mount(&self) -> Option<&str> {
        match self {
            Component::Radar(c) => c.mount.as_deref(),
            Component::Optic(c) => c.mount.as_deref(),
            Component::Sonar(c) => c.mount.as_deref(),
            Component::Jammer(c) => c.mount.as_deref(),
            Component::Warning(c) => c.mount.as_deref(),
            Component::Datalink(c) => c.mount.as_deref(),
            Component::Launcher(c) => c.mounts.first().map(|m| m.as_str()),
            Component::Gun(c) => c.mounts.first().map(|m| m.as_str()),
            Component::FireControl(c) => c.mount.as_deref(),
            Component::Hold(c) => c.mounts.first().map(|m| m.as_str()),
            Component::Supply(c) => c.mount.as_deref(),
            Component::Deck(c) => c.mounts.first().map(|m| m.as_str()),
            Component::Warhead(_) | Component::Wire(_) => None,
        }
    }

    /// Mounts that carry the component.
    pub fn mounts(&self) -> Vec<&str> {
        match self {
            Component::Launcher(Launcher { mounts, .. }) | Component::Gun(Gun { mounts, .. }) | Component::Hold(Hold { mounts, .. }) | Component::Deck(Deck { mounts, .. }) => mounts.iter().map(String::as_str).collect(),
            other => other.mount().into_iter().collect(),
        }
    }

    /// Entry of the definition that names the mounts.
    pub fn mounting(&self) -> &'static str {
        if matches!(self, Component::Launcher(_) | Component::Gun(_) | Component::Hold(_) | Component::Deck(_)) { "mounts" } else { "mount" }
    }

    /// Time in which the component comes out before it works, if it has to.
    pub fn setup(&self) -> Option<Duration> {
        match self {
            Component::Radar(c) => c.setup,
            Component::Optic(c) => c.setup,
            Component::Sonar(c) => c.setup,
            Component::Jammer(c) => c.setup,
            Component::Warning(c) => c.setup,
            Component::Datalink(c) => c.setup,
            Component::Launcher(c) => c.setup,
            Component::Hold(c) => c.setup,
            _ => None,
        }
    }

    /// Whether the component is switched on at first.
    pub fn starts_on(&self) -> bool {
        match self {
            Component::Radar(c) => c.on,
            Component::Optic(c) => c.on,
            Component::Sonar(c) => c.on,
            Component::Jammer(c) => c.on,
            Component::Hold(c) => c.on,
            _ => true,
        }
    }

    /// Units in a full launcher or rounds in a full gun.
    pub fn capacity(&self) -> u32 {
        match self {
            Component::Launcher(c) => c.count,
            Component::Gun(c) => c.rounds,
            _ => 0,
        }
    }

    /// Time in which a supplier fills the component from empty, if it can.
    pub fn refill(&self) -> Option<Duration> {
        match self {
            Component::Launcher(c) => c.refill,
            Component::Gun(c) => c.refill,
            _ => None,
        }
    }
}

fn all_around() -> Angle {
    Angle(std::f64::consts::PI)
}

fn sphere() -> [Angle; 2] {
    [Angle(-std::f64::consts::FRAC_PI_2), Angle(std::f64::consts::FRAC_PI_2)]
}

fn quick() -> Duration {
    Duration(0.5)
}

fn yes() -> bool {
    true
}
