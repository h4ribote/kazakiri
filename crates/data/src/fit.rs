//! Units whose entries contradict each other, or do not go together with the units that they release.

use crate::problem::{Item, list};
use crate::unit::component::{Datalink, FireControl, Launcher, RadarRole, Turret};
use crate::unit::motion::{Dive, Ship};
use crate::unit::{Armor, Class, Component, Motion, Unit};
use crate::{Id, Library, Vec3};

/// Heights of contacts in metres that still count as on the ground of the model.
const GROUNDED: f64 = 0.1;
/// Share of the length and of the width of a body by which points may lie beyond it.
const SLACK: f64 = 0.1;
/// Highest product of the drag of a round or shell and its speed at the muzzle in metres per second.
const MOST_DRAG: f64 = 10.0;

/// Shell or rocket of a launcher that is a cannon.
pub fn shell<'a>(library: &'a Library, launcher: &Launcher) -> Option<&'a Unit> {
    let unit: &Unit = &library.units.get(&launcher.unit)?.value;
    launcher.fires(unit).map(|_| unit)
}

struct Fits<'a> {
    library: &'a Library,
    id: &'a Id,
    unit: &'a Unit,
    found: Vec<(Item, String)>,
}

/// Finds contradictions in a unit whose single entries are all allowed. Whatever depends on the flight of a shell is not among them.
pub(crate) fn check(library: &Library, id: &Id, unit: &Unit) -> Vec<(Item, String)> {
    let mut fits = Fits { library, id, unit, found: vec![] };
    fits.class();
    if fits.body() {
        fits.pivots();
    }
    fits.cannons();
    fits.penetrations();
    fits.traces();
    fits.nets();
    fits.fire_controls();
    fits.setup();
    fits.sounds();
    fits.torpedoes();
    fits.parcel();
    fits.found
}

fn motion(entry: &str) -> Item {
    Item::default().key("motion").key(entry)
}

fn component(name: &str) -> Item {
    Item::default().key("components").key(name)
}

impl Fits<'_> {
    /// Adds a mistake to which several entries contribute.
    fn add(&mut self, items: &[Item], message: String) {
        self.found.push((self.library.cause("unit", self.id, items), message));
    }

    fn class(&mut self) {
        let class = self.unit.class;
        let (name, proper) = match &self.unit.motion {
            Motion::Aircraft(_) => ("aircraft", Class::Aircraft),
            Motion::Helicopter(_) => ("helicopter", Class::Aircraft),
            Motion::Ship(m) if m.dive.is_some() => ("ship\" with \"dive", Class::Submarine),
            Motion::Ship(_) if class == Class::Submarine => {
                return self.add(&[Item::default().key("class"), motion("type")], "a submarine needs a table \"dive\" in its motion".into());
            }
            Motion::Ship(_) => ("ship", Class::Ship),
            Motion::Vehicle(_) => ("vehicle", Class::Vehicle),
            Motion::Torpedo(_) => ("torpedo", Class::Torpedo),
            // A buoy that harms nobody is a thing on the water.
            Motion::Buoy(_) if class == Class::Structure => return,
            Motion::Buoy(_) => ("buoy", Class::Mine),
            Motion::Cloud(_) => ("cloud", Class::Decoy),
            // Missiles may also be decoys that fly.
            Motion::Missile(_) if class.fights() => ("missile", Class::Missile),
            // What stands still may be a building as well as a parked aircraft or vehicle.
            Motion::Missile(_) | Motion::Fixed(_) => return,
        };
        if class != proper {
            self.add(&[Item::default().key("class"), motion("type")], format!("the class \"{class}\" contradicts the motion \"{name}\", to which the class \"{proper}\" belongs"));
        }
    }

    /// Checks the dimensions of ships and vehicles, and tells whether the place of the body in the model is known.
    fn body(&mut self) -> bool {
        let (width, length, low, high) = match &self.unit.motion {
            Motion::Ship(m) => (*m.beam, *m.length, -*m.draft, m.dive.as_ref().map_or(*m.beam, |d| *d.top)),
            Motion::Vehicle(m) => (*m.width, *m.length, 0.0, *m.height),
            _ => return true,
        };
        if let Motion::Ship(Ship { dive: Some(dive), .. }) = &self.unit.motion {
            self.depths(dive);
        }
        if let Motion::Ship(Ship { flooding: Some(f), .. }) = &self.unit.motion
            && f.sinks_with > f.compartments as f64
        {
            let entry = |name: &str| motion("flooding").key(name);
            self.add(&[entry("sinks_with"), entry("compartments")], format!("the ship cannot sink with {} full compartments, because it has only {}", f.sinks_with, f.compartments));
        }
        if let Motion::Ship(ship) = &self.unit.motion {
            self.shores(ship);
        }
        if let Motion::Ship(_) = self.unit.motion
            && width > length
        {
            self.add(&[motion("beam"), motion("length")], format!("the beam of {width:.1}m is larger than the length of {length:.1}m"));
        }
        // The origin of the model lies in the body or at one of its ends, and the center in the middle of the body.
        let center = self.unit.center();
        let (side, end) = (width * (0.5 + SLACK), length * (0.5 + SLACK));
        if center.x.abs() > side || center.z.abs() > end || center.y < low || center.y > high {
            let [x, y, z] = center.to_array();
            let limits = format!("the first value between {:.1} and {side:.1}, the second between {low:.1} and {high:.1}, the third between {:.1} and {end:.1}", -side, -end);
            self.add(&[motion("center"), motion("length")], format!("the center [{x}, {y}, {z}] lies outside of the body; expected {limits}"));
            return false;
        }
        let Motion::Vehicle(vehicle) = &self.unit.motion else { return true };
        if let Some(swims) = vehicle.swims.filter(|s| *s.draft >= high) {
            self.add(&[motion("swims").key("draft"), motion("height")], format!("a vehicle that swims with a draft of {:.1}m lies under water with its whole height of {high:.1}m", *swims.draft));
        }
        let at = |i: usize| motion("contacts").index(i);
        if let Some((i, contact)) = vehicle.contacts.iter().enumerate().find(|(_, c)| c.y.abs() > GROUNDED) {
            self.add(&[at(i)], format!("the contact lies at the height {}m of the model, whose ground is at 0; the second value must be within {GROUNDED}m of it", contact.y));
        }
        let beyond = |c: &Vec3| (c.x - center.x).abs() > side || (c.z - center.z).abs() > end;
        if let Some((i, _)) = vehicle.contacts.iter().enumerate().find(|(_, c)| beyond(c)) {
            let limits = format!("the first value between {:.1} and {:.1}, the third between {:.1} and {:.1}", center.x - side, center.x + side, center.z - end, center.z + end);
            self.add(&[at(i), motion("length"), motion("width")], format!("the contact lies outside of the body; expected {limits}"));
        }
        true
    }

    /// Checks the depths of a submarine, whose sail is under water at periscope depth.
    fn depths(&mut self, dive: &Dive) {
        let entry = |name: &str| motion("dive").key(name);
        if *dive.periscope <= *dive.top {
            self.add(&[entry("periscope"), entry("top")], format!("the periscope depth of {:.1}m must be deeper than the height of the sail of {:.1}m, which would stay above the water", *dive.periscope, *dive.top));
        }
        if *dive.limit <= *dive.periscope {
            self.add(&[entry("limit"), entry("periscope")], format!("the greatest depth of {:.1}m must be deeper than the periscope depth of {:.1}m", *dive.limit, *dive.periscope));
        }
    }

    /// Checks how a ship gets onto a shore: in one way at most, and with a keel that lies highest at the bow.
    fn shores(&mut self, ship: &Ship) {
        let tables: Vec<&str> = [("dive", ship.dive.is_some()), ("beaching", ship.beaching.is_some()), ("cushion", ship.cushion.is_some())].into_iter().filter(|(_, given)| *given).map(|(name, _)| name).collect();
        if let [first, second, ..] = tables[..] {
            self.add(&[motion(second), motion(first)], format!("a ship has either a table \"{first}\" or a table \"{second}\"; remove one of them"));
        }
        let Some(beaching) = &ship.beaching else { return };
        let entry = |name: &str| motion("beaching").key(name);
        if *beaching.draft >= *ship.draft {
            self.add(&[entry("draft"), motion("draft")], format!("the keel lies {:.1}m deep at its foot; that must be less than the draft of the ship of {:.1}m", *beaching.draft, *ship.draft));
        }
        if *beaching.ride >= *beaching.draft {
            self.add(&[entry("ride"), entry("draft")], format!("the foot slides up by {:.1}m; that must be less than its depth of {:.1}m", *beaching.ride, *beaching.draft));
        }
        if *beaching.foot >= *ship.length / 2.0 {
            self.add(&[entry("foot"), motion("length")], format!("the foot lies {:.1}m behind the bow; that must be less than half of the length of {:.1}m", *beaching.foot, *ship.length));
        }
    }

    /// Finds turrets that turn about a point far away from the body.
    fn pivots(&mut self) {
        let [low, high] = self.unit.body();
        let (center, slack) = (self.unit.center(), (high - low).max_element() / 2.0);
        let all = self.unit.components.iter().filter_map(|(name, c)| {
            let (entry, turret): (_, &Turret) = match c {
                Component::Launcher(l) => ("turret", l.turret.as_ref()?),
                Component::Gun(g) => ("turret", g.turret.as_ref()?),
                Component::FireControl(f) => ("director_turret", &f.director_turret),
                _ => return None,
            };
            Some((component(name).key(entry).key("pivot"), turret.pivot?))
        });
        for (item, pivot) in all {
            let offset = pivot - center;
            let distance = offset.distance(offset.clamp(low, high));
            if distance > slack {
                let show = |p: Vec3| (p + center).to_array().map(|v| format!("{v:.1}")).join(", ");
                self.found.push((item, format!("the pivot lies {distance:.0}m outside of the body, which reaches from [{}] to [{}] in the model", show(low), show(high))));
            }
        }
    }

    /// Checks what guns and cannons fire. A round whose drag is high for its speed stops in front of the muzzle, which no calculation of its flight can follow.
    fn cannons(&mut self) {
        for (name, c) in &self.unit.components {
            let fired = match c {
                Component::Gun(g) => Some((g.drag, *g.speed, vec![component(name).key("drag"), component(name).key("speed")])),
                Component::Launcher(l) => shell(self.library, l).and_then(|s| if let Motion::Missile(m) = &s.motion { Some((m.drag, *l.speed, vec![component(name).key("speed"), component(name).key("unit")])) } else { None }),
                _ => None,
            };
            if let Some((drag, speed, items)) = fired.filter(|(drag, speed, _)| drag * speed > MOST_DRAG) {
                self.add(&items, format!("with a drag of {drag} and a speed of {speed}m/s, what is fired stops in front of the muzzle; both multiplied must be at most {MOST_DRAG}"));
            }
            let Component::Launcher(l) = c else { continue };
            if l.error > 0.0 && shell(self.library, l).is_some() {
                self.add(&[component(name).key("error")], "\"error\" moves the target of a missile that steers, but this launcher is a cannon; use \"spread\", or the \"error\" of its \"lob\"".into());
            }
            if let Some(lob) = &l.lob {
                let highest = l.turret.as_ref().map(|t| *t.elevation[1]);
                if self.library.units.contains_key(&l.unit) && shell(self.library, l).is_none() {
                    self.add(&[component(name).key("lob"), component(name).key("unit"), component(name).key("speed")], format!("\"lob\" belongs to launchers with a \"turret\" and a \"speed\" whose missile has no \"stages\", or only such without a \"speed\" and no \"steer\" in its logic; \"{name}\" is none"));
                } else if let Some(highest) = highest.filter(|h| *h < *lob.elevation) {
                    let message = format!("the \"elevation\" of the turret ends at {:.0}deg, so that the barrel never reaches the {:.0}deg of its \"lob\"", highest.to_degrees(), lob.elevation.to_degrees());
                    self.add(&[component(name).key("lob").key("elevation"), component(name).key("turret").key("elevation")], message);
                }
            }
            let harmless = |unit: &Unit| !unit.components.values().any(|c| matches!(c, Component::Warhead(_)));
            if shell(self.library, l).is_some_and(harmless) {
                self.add(&[component(name).key("unit")], format!("the shell \"{}\" has no warhead and does no harm; it needs a component with type = \"warhead\"", l.unit));
            }
            if self.library.units.get(&l.unit).is_some_and(|u| matches!(u.value.class, Class::Shell | Class::Missile) && l.drops(&u.value).is_some() && harmless(&u.value)) {
                self.add(&[component(name).key("unit")], format!("the bomb or rocket \"{}\" has no warhead and does no harm; it needs a component with type = \"warhead\"", l.unit));
            }
            let flies = |u: &Unit| u.class == Class::Missile && matches!(u.motion, Motion::Missile(_)) && l.fires(u).is_none() && l.drops(u).is_none();
            if self.library.units.get(&l.unit).is_some_and(|u| flies(&u.value) && harmless(&u.value)) {
                self.add(&[component(name).key("unit")], format!("the missile \"{}\" has no warhead and does no harm; it needs a component with type = \"warhead\", or the class \"decoy\"", l.unit));
            }
            if shell(self.library, l).is_some_and(|s| matches!(&s.motion, Motion::Missile(m) if m.brake.is_some())) {
                self.add(&[component(name).key("unit"), component(name).key("turret")], format!("\"{}\" has a \"brake\", which no turret takes into account; only bombs of launchers without a \"turret\" can have one", l.unit));
            }
        }
        if let Motion::Missile(m) = &self.unit.motion
            && let Some(brake) = m.brake.filter(|b| *b.after >= *m.lifetime)
        {
            self.add(&[motion("brake").key("after"), motion("lifetime")], format!("the brake would open after {:.1}s, but the flight ends after {:.1}s", *brake.after, *m.lifetime));
        }
    }

    /// Finds weapons that go through no armor at all although units that they are meant for have some.
    fn penetrations(&mut self) {
        let controls: Vec<(&String, &FireControl)> = self.unit.components.iter().filter_map(|(name, c)| if let Component::FireControl(f) = c { Some((name, f)) } else { None }).collect();
        let released = |c: &Component| if let Component::Launcher(l) = c { (l.unit == *self.id).then(|| l.against.clone()) } else { None };
        let releases: Vec<Vec<Class>> = self.library.units.values().flat_map(|u| u.value.components.values()).filter_map(released).collect();
        let armored = |meant: &dyn Fn(Class) -> bool| self.library.units.iter().find(|(_, u)| u.value.armor != Armor::default() && meant(u.value.class)).map(|(id, u)| (id.clone(), u.value.class));
        // Torpedoes and mines only meet what is in the water.
        let swims = matches!(self.unit.motion, Motion::Torpedo(_) | Motion::Buoy(_));
        let meets = |class: Class| !swims || matches!(class, Class::Ship | Class::Submarine);
        let mut found = vec![];
        for (name, c) in &self.unit.components {
            let mut items = vec![component(name)];
            let target = match c {
                Component::Gun(g) if g.penetration <= 0.0 && g.damage > 0.0 => {
                    let users: Vec<_> = controls.iter().filter(|(_, f)| f.weapons.contains(name)).collect();
                    items.extend(users.iter().map(|(control, _)| component(control).key("engages")));
                    // Without a fire control a human chooses what to fire at.
                    armored(&|class| if users.is_empty() { class.attacked(&[]) } else { users.iter().any(|(_, f)| class.attacked(&f.engages)) })
                }
                Component::Warhead(w) if w.penetration <= 0.0 && w.damage > 0.0 => armored(&|class| meets(class) && class.sought(&w.against) && (releases.is_empty() || releases.iter().any(|against| class.attacked(against)))),
                _ => None,
            };
            found.extend(target.map(|(id, class)| (items, format!("without \"penetration\" hardly any damage gets through armor, but the weapon is also meant for the class \"{class}\", to which \"{id}\" with its armor belongs; add the armor in millimetres that it goes through"))));
        }
        found.into_iter().for_each(|(items, message)| self.add(&items, message));
    }

    /// Checks that a unit with a size in holds can be set down on the ground again.
    fn parcel(&mut self) {
        if self.unit.carried.is_some() && !matches!(self.unit.motion, Motion::Vehicle(_) | Motion::Fixed(_)) {
            self.add(&[Item::default().key("carried"), motion("type")], "only vehicles and units that stand on the ground, with the motion \"fixed\", can be carried".into());
        }
    }

    /// Checks that the unit can set up, and that every component has one way of coming out only.
    fn setup(&mut self) {
        let Some(setup) = &self.unit.setup else { return };
        let at = Item::default().key("setup");
        if !matches!(self.unit.motion, Motion::Vehicle(_)) {
            self.add(&[at.clone(), motion("type")], "only a vehicle can set up as a whole; components of other units come out by a \"setup\" time of their own".into());
        }
        let needed = |name: &String| self.unit.components.get(name);
        let twice = setup.needs.iter().enumerate().filter(|(_, name)| needed(name).is_some_and(|c| c.setup().is_some()));
        let twice: Vec<_> = twice.map(|(i, name)| (vec![component(name).key("setup"), at.key("needs").index(i)], format!("the component \"{name}\" comes out with the whole vehicle and cannot have a time of its own; remove one of both"))).collect();
        twice.into_iter().for_each(|(items, message)| self.add(&items, message));
        let used: Vec<&str> = setup.needs.iter().filter_map(needed).flat_map(Component::mounts).collect();
        for low in setup.mounts.keys().filter(|low| !used.contains(&low.as_str())) {
            self.found.push((at.key("mounts").key(low), format!("no component in \"needs\" sits on the mount \"{low}\", so that it is never raised; {}", list(&used))));
        }
    }

    /// Checks what a torpedo and a mine need, that only torpedoes have wires, and which launchers can have limits of depth, height and speed.
    fn torpedoes(&mut self) {
        let runs = matches!(self.unit.motion, Motion::Torpedo(_));
        let of = |wanted: fn(&Component) -> bool| self.unit.components.iter().filter(move |(_, c)| wanted(c)).map(|(name, _)| component(name)).collect::<Vec<_>>();
        let (sonars, wires, warheads) = (of(|c| matches!(c, Component::Sonar(_))), of(|c| matches!(c, Component::Wire(_))), of(|c| matches!(c, Component::Warhead(_))));
        let mut mistakes: Vec<(Vec<Item>, String)> = vec![];
        if runs {
            if warheads.is_empty() {
                mistakes.push((vec![motion("type")], "a torpedo without a warhead does no harm; it needs a component with type = \"warhead\"".into()));
            }
            if sonars.is_empty() && wires.is_empty() {
                mistakes.push((vec![motion("type")], "nothing tells the torpedo where its target is; it needs a component with type = \"sonar\" or type = \"wire\"".into()));
            }
            for (what, all) in [("sonar", &sonars), ("wire", &wires)] {
                mistakes.extend(all.get(1).map(|second| (vec![second.clone(), all[0].clone()], format!("a torpedo has at most one {what}"))));
            }
        } else {
            mistakes.extend(wires.into_iter().map(|wire| (vec![wire, motion("type")], "only units with the motion \"torpedo\" have a wire".into())));
        }
        if matches!(self.unit.motion, Motion::Buoy(_)) {
            match (self.unit.is_mine(), warheads.first()) {
                (true, None) => mistakes.push((vec![motion("type")], "a mine without a warhead does no harm; it needs a component with type = \"warhead\"".into())),
                (false, Some(head)) => mistakes.push((vec![Item::default().key("class"), head.clone()], "a buoy with a warhead is a mine; give it the class \"mine\"".into())),
                _ => {}
            }
        }
        let dives = matches!(&self.unit.motion, Motion::Ship(s) if s.dive.is_some());
        let flies = matches!(self.unit.motion, Motion::Aircraft(_) | Motion::Helicopter(_));
        for (name, c) in &self.unit.components {
            let Component::Launcher(l) = c else { continue };
            if l.depth.is_some() && !dives {
                mistakes.push((vec![component(name).key("depth"), motion("type")], "only a submarine, which has a table \"dive\" in its motion, releases at a depth".into()));
            }
            for entry in [("below", l.below.is_some()), ("slower", l.slower.is_some())].into_iter().filter(|(_, given)| *given && !flies).map(|(entry, _)| entry) {
                mistakes.push((vec![component(name).key(entry), motion("type")], format!("\"{entry}\" limits the releases of aircraft and helicopters, but the unit does not fly")));
            }
        }
        mistakes.into_iter().for_each(|(items, message)| self.add(&items, message));
    }

    /// Checks that only what is in the water hears and is heard there, and what sonars can do.
    fn sounds(&mut self) {
        let runs = matches!(self.unit.motion, Motion::Ship(_) | Motion::Torpedo(_));
        let hovers = matches!(self.unit.motion, Motion::Helicopter(_));
        let hears = runs || matches!(self.unit.motion, Motion::Buoy(_));
        let noise = Item::default().key("noise");
        if self.unit.noise.is_some() && !runs && !matches!(self.unit.motion, Motion::Cloud(_)) {
            self.add(&[noise.clone(), motion("type")], "only units with the motion \"ship\", \"torpedo\" or \"cloud\" make noise in the water".into());
        }
        if let Some(n) = self.unit.noise.filter(|n| n.full < n.quiet) {
            self.add(&[noise.key("full"), noise.key("quiet")], format!("the noise of {} at the highest speed is below that of {} at rest", n.full, n.quiet));
        }
        for (name, c) in &self.unit.components {
            let Component::Sonar(sonar) = c else { continue };
            let at = component(name);
            if hovers && sonar.dipped.is_none() {
                self.add(&[at.clone(), motion("type")], "the sonar of a helicopter hangs on a cable; it needs an entry \"dipped\"".into());
            } else if !hears && !hovers {
                self.add(&[at.clone(), motion("type")], "only units with the motion \"ship\", \"torpedo\", \"buoy\" or \"helicopter\" can carry a sonar".into());
            }
            if sonar.dipped.is_some() && !hovers {
                self.add(&[at.key("dipped"), motion("type")], "only units with the motion \"helicopter\" let a sonar hang into the water".into());
            }
            if sonar.dipped.is_some() && sonar.setup.is_none() {
                self.add(&[at.key("dipped")], "a sonar on the cable of a helicopter needs a time \"setup\" in which it goes down".into());
            }
            if sonar.towed.is_some() && !matches!(self.unit.motion, Motion::Ship(_)) {
                self.add(&[at.key("towed"), motion("type")], "only units with the motion \"ship\" tow a sonar".into());
            }
            if let Some(ping) = sonar.ping.filter(|p| **p < *sonar.range) {
                self.add(&[at.key("ping"), at.key("range")], format!("the ping reaches {:.0}m, less than the {:.0}m at which the noise 1 is heard; it must reach at least as far", *ping, *sonar.range));
            }
        }
    }

    /// Finds radars that shall trace shots, but see none or tell nobody.
    fn traces(&mut self) {
        for (name, c) in &self.unit.components {
            let Component::Radar(radar) = c else { continue };
            let sees = [Class::Shell, Class::Missile].iter().any(|class| class.sought(&radar.detects));
            if radar.traces && !sees {
                self.add(&[component(name).key("traces"), component(name).key("detects")], "\"traces\" follows shells and missiles, but \"detects\" lists neither".into());
            } else if radar.traces && radar.role == RadarRole::Seeker {
                self.add(&[component(name).key("traces"), component(name).key("role")], "\"traces\" has no effect with the role \"seeker\", whose detections are reported to nobody".into());
            }
        }
    }

    /// Finds relays, quiet radars and guided launchers whose partners are missing.
    fn nets(&mut self) {
        let all = &self.unit.components;
        let links = all.values().filter(|c| matches!(c, Component::Datalink(_))).count();
        let lights = all.values().any(|c| matches!(c, Component::Radar(r) if r.role == RadarRole::Fire));
        let hears = all.values().any(|c| matches!(c, Component::Warning(_)));
        let passes = |name: &String, l: &Datalink| {
            all.iter().any(|(other, c)| matches!(c, Component::Datalink(o) if other != name && ((l.mode.hears() && o.mode.tells()) || (o.mode.hears() && l.mode.tells()))))
        };
        let mut mistakes: Vec<(Vec<Item>, String)> = vec![];
        for (name, c) in all {
            let entry = |entry: &str| component(name).key(entry);
            match c {
                Component::Datalink(l) if l.relays && links < 2 => mistakes.push((vec![entry("relays")], "\"relays\" passes news on to the other datalinks of the unit, which has none; add one with the net of its partners".into())),
                Component::Datalink(l) if l.relays && !passes(name, l) => mistakes.push((vec![entry("relays"), entry("mode")], "\"relays\" passes nothing on, because no pair of the datalinks of the unit has one that hears and one that tells; change a \"mode\"".into())),
                Component::Radar(r) if r.quiet_beyond.is_some() && r.role == RadarRole::Seeker => mistakes.push((vec![entry("quiet_beyond"), entry("role")], "\"quiet_beyond\" has no effect with the role \"seeker\"; a missile switches its radar by its logic".into())),
                Component::Radar(r) if r.ducks_after.is_some() && r.role == RadarRole::Seeker => mistakes.push((vec![entry("ducks_after"), entry("role")], "\"ducks_after\" has no effect with the role \"seeker\"; a missile switches its radar by its logic".into())),
                Component::Launcher(l) if l.at_radars && !hears => mistakes.push((vec![entry("at_radars")], "nothing hears the radars of targets for this launcher; the unit needs a component with type = \"warning\"".into())),
                Component::Launcher(l) if l.at_radars && l.releases_at_places() => mistakes.push((vec![entry("at_radars"), entry(if l.at_places { "at_places" } else { "lob" })], "\"at_radars\" asks for a target whose radar is heard, but the launcher also releases at mere places".into())),
                Component::Radar(r) if r.quiet_beyond.is_some() && links == 0 => mistakes.push((vec![entry("quiet_beyond")], "\"quiet_beyond\" needs a component with type = \"datalink\", over which others tell the unit what they see".into())),
                Component::Launcher(l) if l.guided && !l.needs_target => mistakes.push((vec![entry("guided"), entry("needs_target")], "\"guided\" asks for a target that a fire radar measures, but \"needs_target\" is false".into())),
                Component::Launcher(l) if l.guided && l.releases_at_places() => mistakes.push((vec![entry("guided"), entry(if l.at_places { "at_places" } else { "lob" })], "\"guided\" asks for a target that a fire radar measures, but the launcher also releases at mere places".into())),
                Component::Launcher(l) if l.guided && links == 0 && !lights => mistakes.push((vec![entry("guided")], "nothing measures targets for this launcher; the unit needs a radar with role = \"fire\" or a component with type = \"datalink\"".into())),
                _ => {}
            }
        }
        mistakes.into_iter().for_each(|(items, message)| self.add(&items, message));
    }

    fn fire_controls(&mut self) {
        let controls = || self.unit.components.iter().filter_map(|(name, c)| if let Component::FireControl(f) = c { Some((name, f)) } else { None });
        let mut mistakes: Vec<(Vec<Item>, String)> = vec![];
        for (n, (name, control)) in controls().enumerate() {
            for (i, weapon) in control.weapons.iter().enumerate() {
                let item = component(name).key("weapons").index(i);
                if let Some((other, first)) = controls().take(n).find(|(_, f)| f.weapons.contains(weapon)) {
                    let at = first.weapons.iter().position(|w| w == weapon).unwrap();
                    mistakes.push((vec![item.clone(), component(other).key("weapons").index(at)], format!("the weapon \"{weapon}\" belongs to both \"{other}\" and \"{name}\"; only one fire control can use it")));
                }
                if matches!(self.unit.components.get(weapon), Some(Component::Gun(g)) if g.turret.is_none()) {
                    mistakes.push((vec![item.clone(), component(weapon)], format!("the gun \"{weapon}\" has no \"turret\", so that no fire control can aim it; add one, or leave the gun to the human who steers the unit")));
                }
                let Some(Component::Launcher(launcher)) = self.unit.components.get(weapon) else { continue };
                if control.engages.is_empty() || control.engages.iter().any(|c| c.attacked(&launcher.against)) {
                    continue;
                }
                let list = |classes: &[Class]| classes.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
                let against = if launcher.against.is_empty() { "without \"against\" is not meant for them".to_string() } else { format!("is \"against\" {}", list(&launcher.against)) };
                let message = format!("\"{name}\" never uses \"{weapon}\", because it engages {}, but the launcher {against}", list(&control.engages));
                mistakes.push((vec![component(name).key("engages"), component(weapon).key("against"), item], message));
            }
        }
        mistakes.into_iter().for_each(|(items, message)| self.add(&items, message));
    }
}
