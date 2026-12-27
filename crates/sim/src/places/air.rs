//! Aircraft that start in the air without the speed that carries them, or on a runway without wheels.

use super::Places;
use kazakiri_data::mission::Start;
use kazakiri_data::problem::Item;

impl Places<'_> {
    pub(super) fn air_starts(&mut self) {
        for (name, placement) in &self.mission.units {
            let Some(craft) = self.kinds.get(&placement.unit).ok().and_then(|k| k.aircraft.as_ref()) else { continue };
            let at = Item::default().key("units").key(name).key("start");
            let (item, mistake) = match &placement.start {
                Start::Runway(_) => (at.key("runway"), (!craft.has_gear()).then(|| "the aircraft has no \"legs\" on which it could stand; start it in the air".to_string())),
                Start::At(start) => {
                    let needed = craft.flying_speed(*start.altitude).ceil();
                    (at.key("speed"), (*start.speed < needed).then(|| format!("the aircraft starts in the air and needs a speed of at least {needed:.0}m/s at this altitude; on the ground it starts with {{ runway = \"...\" }}")))
                }
            };
            if let Some(message) = mistake.filter(|_| !(self.known)(&item)) {
                self.found.push((item, message));
            }
        }
    }
}
