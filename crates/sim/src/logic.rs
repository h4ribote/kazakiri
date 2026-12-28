//! Weapon logic: blocks of a definition compiled into a program over signal slots.

use crate::kind::Mistakes;
use crate::unit::Unit;
use crate::world::TICK;
use glam::{DQuat, DVec3};
use kazakiri_data::problem::{hint, list, similar};
use kazakiri_data::unit::component::OpticRole;
use kazakiri_data::unit::logic::{Block, Law, SignalType};
use kazakiri_data::unit::{Component, Motion};
use kazakiri_terrain::Terrain;

/// Time over which the turning rate of a mere direction is averaged.
const BEARING_MEMORY: f64 = 0.3;
/// Share of the possible load with which `Clear` ends a dive, time until a pull-up takes effect, and time in which the last metres are given up.
const PULL_UP: f64 = 0.5;
const REACTION: f64 = 0.5;
const SETTLING: f64 = 0.5;
/// Turning rate for each radian of deviation with which `Weave` follows its swings.
const SWINGING: f64 = 1.0;
/// Rate with which `AtDepth` corrects the vertical speed. The depth follows at a quarter of it, so that it does not swing.
const LEVELING: f64 = 1.2;

/// Value of a signal at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Signal {
    #[default]
    Empty,
    Track {
        position: DVec3,
        velocity: DVec3,
    },
    Bearing(DVec3),
    Number(f64),
    Flag(bool),
    Vector(DVec3),
}

impl Signal {
    /// Value of a flag; everything else, including an empty signal, is false.
    pub fn flag(self) -> bool {
        self == Signal::Flag(true)
    }
}

/// Where the value of an offered signal comes from.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Source {
    Time,
    Altitude,
    Height,
    Speed,
    Launch,
    Track(usize),
    Jam(usize),
    Threat,
    /// What the sonar of a torpedo follows, and the target that its wire tells.
    Homing,
    Wire,
}

/// What a block with a reserved name acts on; the numbers are indices of components.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Effect {
    Steer,
    On(usize),
    Cue(usize),
    Detonate(usize),
    Ping,
}

fn offered(def: &kazakiri_data::Unit) -> Vec<(String, SignalType, Source)> {
    use SignalType::*;
    let mut all: Vec<(String, SignalType, Source)> = vec![
        ("self.time".into(), Number, Source::Time),
        ("self.altitude".into(), Number, Source::Altitude),
        ("self.height".into(), Number, Source::Height),
        ("self.speed".into(), Number, Source::Speed),
        ("launch.track".into(), Target, Source::Launch),
    ];
    for (i, (name, component)) in def.components.iter().enumerate() {
        let mut add = |port: &str, source| all.push((format!("{name}.{port}"), Target, source));
        match component {
            Component::Radar(_) => {
                add("track", Source::Track(i));
                add("jam", Source::Jam(i));
            }
            Component::Warning(_) => add("threat", Source::Threat),
            Component::Datalink(_) => add("track", Source::Track(i)),
            Component::Optic(o) if o.role == OpticRole::Seeker => add("track", Source::Track(i)),
            Component::Optic(_) => {}
            Component::Sonar(_) if runs(def) => add("track", Source::Homing),
            Component::Sonar(_) => {}
            Component::Wire(_) => add("track", Source::Wire),
            Component::Jammer(_) => {}
            Component::Launcher(_) => {}
            Component::Gun(_) => {}
            Component::FireControl(_) => {}
            Component::Hold(_) => {}
            Component::Supply(_) => {}
            Component::Deck(_) => {}
            Component::Warhead(_) => {}
        }
    }
    all
}

/// Whether the unit is a torpedo.
fn runs(def: &kazakiri_data::Unit) -> bool {
    matches!(def.motion, Motion::Torpedo(_))
}

fn accepted(def: &kazakiri_data::Unit) -> Vec<(String, SignalType, Effect)> {
    let mut all = vec![];
    if matches!(def.motion, Motion::Missile(_) | Motion::Torpedo(_)) {
        all.push(("steer".to_string(), SignalType::Vector, Effect::Steer));
    }
    for (i, (name, component)) in def.components.iter().enumerate() {
        match component {
            Component::Radar(_) => {
                all.push((format!("{name}.on"), SignalType::Flag, Effect::On(i)));
                all.push((format!("{name}.cue"), SignalType::Target, Effect::Cue(i)));
            }
            Component::Optic(o) => {
                all.push((format!("{name}.on"), SignalType::Flag, Effect::On(i)));
                if o.role == OpticRole::Seeker {
                    all.push((format!("{name}.cue"), SignalType::Target, Effect::Cue(i)));
                }
            }
            Component::Sonar(s) => {
                all.push((format!("{name}.on"), SignalType::Flag, Effect::On(i)));
                if s.ping.is_some() && runs(def) {
                    all.push((format!("{name}.ping"), SignalType::Flag, Effect::Ping));
                }
            }
            Component::Jammer(_) => all.push((format!("{name}.on"), SignalType::Flag, Effect::On(i))),
            Component::Warhead(_) => all.push((format!("{name}.detonate"), SignalType::Flag, Effect::Detonate(i))),
            Component::Wire(_) => {}
            Component::Warning(_) => {}
            Component::Datalink(_) => {}
            Component::Launcher(_) => {}
            Component::Gun(_) => {}
            Component::FireControl(_) => {}
            Component::Hold(_) => {}
            Component::Supply(_) => {}
            Component::Deck(_) => {}
        }
    }
    all
}

/// Signals that the blocks of a definition can read, with their types.
pub fn signals(def: &kazakiri_data::Unit) -> Vec<(String, SignalType)> {
    offered(def).into_iter().map(|(name, kind, _)| (name, kind)).collect()
}

/// Names of blocks that act on the unit, with the type that each one needs.
pub fn switches(def: &kazakiri_data::Unit) -> Vec<(String, SignalType)> {
    accepted(def).into_iter().map(|(name, kind, _)| (name, kind)).collect()
}

/// A block with its inputs resolved to slots.
#[derive(Clone, Debug)]
enum Op {
    Select(Vec<usize>),
    Range(usize),
    Compare(usize, f64, f64),
    Present(usize),
    All(Vec<usize>),
    Any(Vec<usize>),
    Not(usize),
    Latch(usize),
    When(usize, usize, Option<usize>),
    Hold(usize, f64),
    ProNav(usize, f64),
    Pursuit(usize, f64),
    Skim(usize, f64),
    Clear(usize, f64),
    Weave(usize, f64, f64),
    AtDepth(usize, f64, f64),
}

impl Op {
    /// Number of values that the block remembers.
    fn memory(&self) -> usize {
        match self {
            Op::Latch(_) | Op::Weave(..) => 1,
            Op::Hold(..) | Op::ProNav(..) => 2,
            _ => 0,
        }
    }
}

/// Blocks in an order in which every input is ready before it is used.
#[derive(Clone, Debug, Default)]
pub struct Program {
    /// Number of signals. The offered ones come first, in the order of `inputs`.
    pub slots: usize,
    /// Number of values that the blocks remember between two runs.
    pub memory: usize,
    /// Name of every signal.
    names: Vec<String>,
    pub(crate) inputs: Vec<Source>,
    pub(crate) effects: Vec<(Effect, usize)>,
    /// Blocks with the slot of their result and the first value that they remember.
    ops: Vec<(Op, usize, usize)>,
}

/// Names that a block reads.
fn reads(block: &Block) -> Vec<&String> {
    match block {
        Block::Select { first } => first.iter().collect(),
        Block::All { inputs } | Block::Any { inputs } => inputs.iter().collect(),
        Block::When { condition, then, otherwise } => [Some(condition), Some(then), otherwise.as_ref()].into_iter().flatten().collect(),
        Block::Range { input }
        | Block::Compare { input, .. }
        | Block::Present { input }
        | Block::Not { input }
        | Block::Latch { input }
        | Block::Hold { input, .. }
        | Block::Guide { input, .. }
        | Block::Skim { input, .. }
        | Block::Clear { input, .. }
        | Block::Weave { input, .. }
        | Block::AtDepth { input, .. } => vec![input],
    }
}

/// Order of the blocks by their inputs, and one loop among the blocks that cannot be ordered.
fn sort(blocks: &[(&String, &Block)]) -> (Vec<usize>, Option<String>) {
    let find = |name: &String| blocks.iter().position(|(n, _)| *n == name);
    let mut order: Vec<usize> = vec![];
    let waits = |i: usize, order: &[usize]| reads(blocks[i].1).into_iter().filter_map(find).find(|j| !order.contains(j));
    while let Some(next) = (0..blocks.len()).find(|i| !order.contains(i) && waits(*i, &order).is_none()) {
        order.push(next);
    }
    let Some(first) = (0..blocks.len()).find(|i| !order.contains(i)) else { return (order, None) };
    let mut path = vec![first];
    loop {
        let next = waits(path[path.len() - 1], &order).unwrap();
        if let Some(start) = path.iter().position(|p| *p == next) {
            let names: Vec<&str> = path[start..].iter().chain([&next]).map(|i| blocks[*i].0.as_str()).collect();
            return (order, Some(names.join(" <- ")));
        }
        path.push(next);
    }
}

impl Program {
    /// Resolves names, checks types and sorts the blocks. The error lists all mistakes.
    pub fn compile(def: &kazakiri_data::Unit) -> Result<Program, Mistakes> {
        if def.logic.is_empty() {
            return Ok(Program::default());
        }
        let (offered, accepted) = (offered(def), accepted(def));
        let blocks: Vec<(&String, &Block)> = def.logic.iter().collect();
        let mut mistakes = Mistakes::default();
        let mut unread: Vec<&str> = vec![];

        for (name, block) in &blocks {
            let mut report = |message: String| mistakes.add(&["logic", name], message);
            if offered.iter().any(|(n, ..)| n == *name) {
                report("a component already produces a signal with this name".into());
            }
            let empty = match block {
                Block::Select { first } => first.is_empty().then_some("first"),
                Block::All { inputs } | Block::Any { inputs } => inputs.is_empty().then_some("inputs"),
                _ => None,
            };
            if let Some(field) = empty {
                report(format!("\"{field}\" needs at least one signal"));
            }
            if matches!(block, Block::Compare { above: None, below: None, .. }) {
                report("a comparison needs \"above\", \"below\" or both".into());
            }
            for input in reads(block) {
                if !offered.iter().any(|(n, ..)| n == input) && !def.logic.contains_key(input) {
                    let known = offered.iter().map(|(n, ..)| n.as_str()).chain(blocks.iter().map(|(n, _)| n.as_str()).filter(|n| n != name));
                    report(format!("there is no signal \"{input}\"; {}", hint(input, known)));
                }
            }
            if accepted.iter().any(|(n, ..)| n == *name) {
                continue;
            }
            if name.contains('.') {
                report(format!("there is no switch with this name; {}", hint(name, accepted.iter().map(|(n, ..)| n.as_str()))));
            } else if !blocks.iter().any(|(_, b)| reads(b).contains(name)) {
                unread.push(name);
            }
        }
        // Without the last block, everything that leads to it seems useless.
        let guided = accepted.iter().find(|(_, _, e)| matches!(e, Effect::Steer)).map(|(n, ..)| n).filter(|n| !def.logic.contains_key(*n));
        match guided {
            Some(steer) if !unread.is_empty() && unread.iter().all(|n| similar(n, [steer.as_str()]).is_empty()) => {
                mistakes.add(&["logic"], format!("a {} needs a block named \"{steer}\"; without it, nothing reads {}", if runs(def) { "torpedo" } else { "missile" }, unread.join(", ")));
            }
            _ => {
                for name in unread {
                    let effects = hint(name, accepted.iter().map(|(n, ..)| n.as_str()));
                    mistakes.add(&["logic", name], format!("no block reads this signal, and it does not act on the unit; {effects}"));
                }
            }
        }
        let (order, cycle) = sort(&blocks);
        if let Some(cycle) = cycle {
            mistakes.add(&["logic"], format!("blocks depend on each other in a circle: {cycle}"));
        }

        let mut known: Vec<(&str, SignalType)> = offered.iter().map(|(n, t, _)| (n.as_str(), *t)).collect();
        let mut program = Program { inputs: offered.iter().map(|(.., source)| *source).collect(), ..Default::default() };
        for i in order {
            let (name, block) = blocks[i];
            // A block with a mistake has no type, and blocks that read it are not checked further.
            let Some((op, kind)) = translate(name, block, &known, &mut mistakes) else { continue };
            if let Some((_, wanted, effect)) = accepted.iter().find(|(n, ..)| n == name) {
                if *wanted != kind {
                    mistakes.add(&["logic", name], format!("the block gives a {}, but a {} is needed here", word(kind), word(*wanted)));
                }
                program.effects.push((*effect, known.len()));
            }
            let memory = op.memory();
            program.ops.push((op, known.len(), program.memory));
            program.memory += memory;
            known.push((name, kind));
        }
        program.slots = known.len();
        program.names = known.iter().map(|(n, _)| n.to_string()).collect();
        if mistakes.0.is_empty() { Ok(program) } else { Err(mistakes) }
    }

    /// Whether a block switches a component on and off, given by its index.
    pub(crate) fn switches(&self, component: usize) -> bool {
        self.effects.iter().any(|(e, _)| matches!(e, Effect::On(c) if *c == component))
    }

    /// Evaluates the blocks. The offered signals must be in their slots.
    pub(crate) fn run(&self, signals: &mut [Signal], memory: &mut [Signal], here: &Here) {
        for (op, slot, first) in &self.ops {
            signals[*slot] = evaluate(op, signals, &mut memory[*first..*first + op.memory()], here);
        }
    }
}

fn word(kind: SignalType) -> &'static str {
    match kind {
        SignalType::Target => "target",
        SignalType::Number => "number",
        SignalType::Flag => "flag",
        SignalType::Vector => "vector",
    }
}

/// Resolves the inputs of a block whose inputs are all known, and finds the type of its result.
fn translate(name: &str, block: &Block, known: &[(&str, SignalType)], mistakes: &mut Mistakes) -> Option<(Op, SignalType)> {
    use SignalType::*;
    let slot = |input: &String| known.iter().position(|(n, _)| n == input);
    let mut need = |input: &String, wanted: SignalType| -> Option<usize> {
        let i = slot(input)?;
        if known[i].1 != wanted {
            let fitting: Vec<&str> = known.iter().filter(|(_, t)| *t == wanted).map(|(n, _)| *n).collect();
            mistakes.add(&["logic", name], format!("\"{input}\" is a {}, but a {} is needed; {}", word(known[i].1), word(wanted), list(&fitting)));
            return None;
        }
        Some(i)
    };
    let mut all = |inputs: &[String], wanted: SignalType| -> Option<Vec<usize>> {
        let slots: Vec<Option<usize>> = inputs.iter().map(|i| need(i, wanted)).collect();
        slots.into_iter().collect()
    };
    Some(match block {
        Block::Select { first } => {
            let kind = known[slot(first.first()?)?].1;
            (Op::Select(all(first, kind)?), kind)
        }
        Block::All { inputs } => (Op::All(all(inputs, Flag)?), Flag),
        Block::Any { inputs } => (Op::Any(all(inputs, Flag)?), Flag),
        Block::Range { input } => (Op::Range(need(input, Target)?), Number),
        Block::Compare { input, above, below } => (Op::Compare(need(input, Number)?, above.map_or(f64::NEG_INFINITY, |n| n.0), below.map_or(f64::INFINITY, |n| n.0)), Flag),
        Block::Present { input } => (Op::Present(slot(input)?), Flag),
        Block::Not { input } => (Op::Not(need(input, Flag)?), Flag),
        Block::Latch { input } => (Op::Latch(need(input, Flag)?), Flag),
        Block::When { condition, then, otherwise } => {
            let kind = known[slot(then)?].1;
            let condition = need(condition, Flag);
            let otherwise = match otherwise {
                Some(other) => Some(need(other, kind)?),
                None => None,
            };
            (Op::When(condition?, slot(then)?, otherwise), kind)
        }
        Block::Hold { input, time } => (Op::Hold(slot(input)?, **time), known[slot(input)?].1),
        Block::Guide { input, law: Law::ProNav(gain) } => (Op::ProNav(need(input, Target)?, *gain), Vector),
        Block::Guide { input, law: Law::Pursuit(gain) } => (Op::Pursuit(need(input, Target)?, *gain), Vector),
        Block::Skim { input, height } => (Op::Skim(need(input, Vector)?, **height), Vector),
        Block::Clear { input, height } => (Op::Clear(need(input, Vector)?, **height), Vector),
        Block::Weave { input, angle, period } => (Op::Weave(need(input, Target)?, **angle, **period), Vector),
        Block::AtDepth { input, depth, clear } => (Op::AtDepth(need(input, Vector)?, **depth, **clear), Vector),
    })
}

/// What the blocks know about their own unit.
pub(crate) struct Here<'a> {
    pub time: f64,
    pub position: DVec3,
    pub velocity: DVec3,
    /// Highest sideways acceleration that the unit reaches now.
    pub load: f64,
    pub terrain: &'a Terrain,
}

impl Here<'_> {
    /// Height of the surface under the place that the unit reaches after a time.
    fn surface(&self, after: f64) -> f64 {
        let p = self.position + self.velocity * after;
        self.terrain.surface(p.x, p.z)
    }

    /// Height of the ground there, also under the sea.
    fn ground(&self, after: f64) -> f64 {
        let p = self.position + self.velocity * after;
        self.terrain.ground(p.x, p.z)
    }
}

fn evaluate(op: &Op, signals: &[Signal], memory: &mut [Signal], here: &Here) -> Signal {
    match op {
        Op::Select(inputs) => inputs.iter().map(|i| signals[*i]).find(|s| *s != Signal::Empty).unwrap_or_default(),
        Op::Range(i) => match signals[*i] {
            Signal::Track { position, .. } => Signal::Number(position.distance(here.position)),
            _ => Signal::Empty,
        },
        Op::Compare(i, above, below) => Signal::Flag(matches!(signals[*i], Signal::Number(v) if v > *above && v < *below)),
        Op::Present(i) => Signal::Flag(signals[*i] != Signal::Empty),
        Op::All(inputs) => Signal::Flag(inputs.iter().all(|i| signals[*i].flag())),
        Op::Any(inputs) => Signal::Flag(inputs.iter().any(|i| signals[*i].flag())),
        Op::Not(i) => Signal::Flag(!signals[*i].flag()),
        Op::Latch(i) => {
            if signals[*i].flag() {
                memory[0] = Signal::Flag(true);
            }
            Signal::Flag(memory[0].flag())
        }
        Op::When(condition, then, otherwise) => {
            if signals[*condition].flag() {
                signals[*then]
            } else {
                otherwise.map_or(Signal::Empty, |i| signals[i])
            }
        }
        Op::Hold(i, time) => {
            if signals[*i] != Signal::Empty {
                (memory[0], memory[1]) = (signals[*i], Signal::Number(here.time));
            }
            let Signal::Number(since) = memory[1] else { return Signal::Empty };
            let age = here.time - since;
            match memory[0] {
                _ if age > *time => Signal::Empty,
                Signal::Track { position, velocity } => Signal::Track { position: position + velocity * age, velocity },
                other => other,
            }
        }
        Op::ProNav(i, gain) => navigate(signals[*i], *gain, memory, here),
        Op::Pursuit(i, gain) => direction_to(signals[*i], here).map_or(Signal::Empty, |toward| Signal::Vector(pursue(toward, *gain, here))),
        Op::Weave(i, angle, period) => {
            let toward = direction_to(signals[*i], here).map(|d| d.with_y(0.0)).filter(|d| d.length() > 0.0);
            let held = if let Signal::Vector(v) = memory[0] { Some(v) } else { None };
            let course = toward.or(held).unwrap_or(here.velocity.with_y(0.0)).normalize_or(DVec3::NEG_Z);
            memory[0] = Signal::Vector(course);
            let swing = angle * (std::f64::consts::TAU * here.time / period).sin();
            Signal::Vector(pursue(DQuat::from_rotation_y(-swing) * course, SWINGING, here))
        }
        Op::AtDepth(i, depth, clear) => {
            let wanted = if let Signal::Vector(v) = signals[*i] { v } else { DVec3::ZERO };
            let speed = here.velocity.length();
            let ground = (0..=5).map(|t| here.ground(t as f64)).fold(f64::MIN, f64::max);
            let level = (-depth).max(ground + clear) - here.position.y;
            Signal::Vector(wanted.with_y(LEVELING * ((LEVELING / 4.0 * level).clamp(-0.5 * speed, 0.5 * speed) - here.velocity.y)))
        }
        Op::Skim(i, height) => {
            let wanted = if let Signal::Vector(v) = signals[*i] { v } else { DVec3::ZERO };
            let speed = here.velocity.length();
            let level = here.surface(0.0) + height - here.position.y;
            // Rising ground ahead asks for the climb that just clears it.
            let ahead = (1..=5).map(|t| (here.surface(t as f64) + height - here.position.y) / t as f64).fold(0.0, f64::max);
            let climb = if ahead > 0.0 { ahead.max(0.6 * level) } else { 0.6 * level };
            Signal::Vector(wanted.with_y(2.0 * (climb.clamp(-0.25 * speed, 0.6 * speed) - here.velocity.y)))
        }
        Op::Clear(i, height) => match signals[*i] {
            Signal::Vector(wanted) => {
                // Counts from the height at which a pull-up that begins now takes effect.
                let room = here.position.y + here.velocity.y.min(0.0) * REACTION - height - here.surface(0.0).max(here.surface(1.0));
                // In a steep dive only a part of the load across the path points upward.
                let upward = here.velocity.with_y(0.0).length_squared() / here.velocity.length_squared().max(1.0);
                let steepest = if room > 0.0 { (2.0 * PULL_UP * here.load * upward * room).sqrt().min(room / SETTLING) } else { room };
                let up = 3.0 * (-steepest - here.velocity.y);
                if up <= wanted.y {
                    return Signal::Vector(wanted);
                }
                // Turning gets what the pull-up leaves of the load.
                let rest = (here.load * here.load - up * up).max(0.0).sqrt();
                Signal::Vector(wanted.with_y(0.0).clamp_length_max(rest).with_y(up))
            }
            other => other,
        },
    }
}

/// Way to a target, or only a direction toward it.
fn direction_to(target: Signal, here: &Here) -> Option<DVec3> {
    match target {
        Signal::Track { position, .. } => Some(position - here.position),
        Signal::Bearing(direction) => Some(direction),
        _ => None,
    }
}

/// Acceleration that turns the course toward a direction, at a number of radians per second for each radian of deviation.
fn pursue(toward: DVec3, gain: f64, here: &Here) -> DVec3 {
    let along = here.velocity.normalize_or_zero();
    let across = toward - along * toward.dot(along);
    let angle = across.length().atan2(toward.dot(along));
    // Straight away from the target every side is equal, and the turn to the right is taken.
    let side = across.try_normalize().unwrap_or(along.cross(DVec3::Y).normalize_or_zero());
    side * here.velocity.length() * gain * angle
}

/// Proportional navigation. Without a distance the rate of the direction is averaged, and the own speed stands for the closing speed.
fn navigate(target: Signal, gain: f64, memory: &mut [Signal], here: &Here) -> Signal {
    let (rate, sight, closing) = match target {
        Signal::Track { position, velocity } => {
            let (offset, relative) = (position - here.position, velocity - here.velocity);
            let sight = offset.normalize_or_zero();
            memory.fill(Signal::Empty);
            (offset.cross(relative) / offset.length_squared().max(1.0), sight, -relative.dot(sight))
        }
        Signal::Bearing(sight) => {
            let mut rate = if let Signal::Vector(v) = memory[1] { v } else { DVec3::ZERO };
            if let Signal::Bearing(last) = memory[0] {
                rate += (last.cross(sight) / TICK - rate) * (TICK / BEARING_MEMORY);
            }
            (memory[0], memory[1]) = (Signal::Bearing(sight), Signal::Vector(rate));
            (rate, sight, here.velocity.dot(sight))
        }
        _ => {
            memory.fill(Signal::Empty);
            return Signal::Empty;
        }
    };
    Signal::Vector(rate.cross(sight) * gain * closing.max(0.0))
}

impl Unit {
    /// Value of a signal of the logic by its name; empty for unknown names and for units without logic.
    pub fn signal(&self, name: &str) -> Signal {
        self.kind.program.names.iter().position(|n| n == name).map_or(Signal::Empty, |slot| self.signals[slot])
    }

    /// Wanted acceleration from the logic of the unit.
    pub(crate) fn steering(&self) -> Option<DVec3> {
        let slot = self.kind.program.effects.iter().find(|(e, _)| matches!(e, Effect::Steer))?.1;
        if let Signal::Vector(v) = self.signals[slot] { Some(v) } else { None }
    }

    /// Target that the logic assigns to a radar.
    pub(crate) fn cue(&self, component: usize) -> Signal {
        let slot = self.kind.program.effects.iter().find(|(e, _)| matches!(e, Effect::Cue(c) if *c == component));
        slot.map_or(Signal::Empty, |(_, slot)| self.signals[*slot])
    }

    /// Whether the logic sets off a warhead, given by its index among the components.
    pub fn detonates(&self, component: usize) -> bool {
        self.kind.program.effects.iter().any(|(e, slot)| matches!(e, Effect::Detonate(c) if *c == component) && self.signals[*slot].flag())
    }
}
