//! Texts about water in the hull of a ship.

use super::Words;

/// Texts that the display of the compartments shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Leaking {
    /// Name of the display, and whether the water rises, falls or stays.
    Flooding,
    Rises,
    Falls,
    Stays,
    /// What to do while the water rises, and while it is about to sink the ship.
    SlowDown,
    Danger,
    /// The same for a submarine under water.
    ComeUp,
}

impl Words {
    pub fn leaking(&self, text: Leaking) -> &'static str {
        self.pick(match text {
            Leaking::Flooding => ["浸水", "WATER"],
            Leaking::Rises => ["増加中", "RISES"],
            Leaking::Falls => ["排水中", "PUMPED OUT"],
            Leaking::Stays => ["変化なし", "STEADY"],
            Leaking::SlowDown => ["浸水。速さを落とすと水が減る", "WATER COMES IN   Slow down to let the pumps win"],
            Leaking::Danger => ["このままでは沈む。速さを落とす", "THE SHIP WILL SINK   Slow down now"],
            Leaking::ComeUp => ["このままでは沈む。浮上する", "THE BOAT WILL SINK   Come up now"],
        })
    }
}
