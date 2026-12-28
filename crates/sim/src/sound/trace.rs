//! Works out where a source of sound is from the directions in which it is heard.
//!
//! One direction leaves the distance open, and so do all of them while both sides go straight on. A turn of the listener, or a second listener, closes the triangle. Several estimates begin at different distances and are weighted by how well they explain what is heard. Loudness is a weak hint, because nobody knows how noisy the source is.

use crate::ship::wrap;
use glam::{DMat2, DVec2};

/// Distances in metres between which a source is looked for, and the number of estimates between them.
const DISTANCES: [f64; 2] = [400.0, 60_000.0];
const COUNT: usize = 6;
/// Ways in which a source may behave: variance that its velocity, in m2/s2, and the logarithm of its loudness gain in every second. It usually keeps its course and its noise, but it may turn, or become louder or fainter all of a sudden. The last one stands for a source about which everything was wrong.
const STEADY: [f64; 2] = [5e-4, 1e-5];
const CHANGES: [[f64; 2]; 3] = [[0.2, 1e-5], [5e-4, 0.03], [0.02, 1e-5]];
/// Logarithm of the advantage in likelihood with which each change is believed, and the time in seconds after which one that explains nothing better is given up.
const BELIEVED: [f64; 3] = [6.0, 6.0, 10.0];
const FORGOTTEN: [f64; 3] = [60.0, 60.0, 900.0];
/// Share that each change has in the answer before it is believed.
const DOUBT: [f64; 3] = [0.1, 0.1, 0.0];
/// Distances in metres between which the variance of the velocity grows with the square of the distance up to its full value, so that turns of the source look equally likely at all of them and tell nothing about the distance.
const TURNS: [f64; 2] = [100.0, 8000.0];
/// Distance from an echo at which an expected place counts as wrong, as a multiple of the error of the echo.
const REFUTED: f64 = 2.5;
/// Share by which the distance may have been wrong when the source seems to have turned.
const MISJUDGED: f64 = 0.2;
/// Behavior that is expected of a source which nobody hears any more.
const SILENT: [f64; 2] = [0.02, 1e-5];
/// Smallest distance in metres with which angles are calculated.
const NEAREST: f64 = 50.0;
/// Longer half-axis of the ellipse of the standard deviation, in metres and as a share of the distance, below which a place is good enough. It stays good up to a multiple of that.
const FIX: [f64; 2] = [300.0, 0.15];
const KEEP: f64 = 2.0;

/// What a listener hears of a source at one moment. Places are given to the east and to the south.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub time: f64,
    /// Place and velocity of the listener.
    pub from: DVec2,
    pub velocity: DVec2,
    pub direction: DVec2,
    /// Standard deviation of the direction in radians.
    pub error: f64,
    /// Distance at which a source of the expected noise would be as loud.
    pub distance: f64,
    /// Standard deviation of the logarithm of that distance by which the loudness varies from one moment to the next.
    pub flutter: f64,
}

/// What is known about a source before it is located.
#[derive(Clone, Copy, Debug)]
pub struct Expected {
    /// Usual speed along each axis in metres per second.
    pub speed: f64,
    /// Standard deviation of the logarithm of the distance that a guess from the loudness has, because the noise of the source is not known exactly.
    pub noise: f64,
}

/// Place of a source as far as it is known.
#[derive(Clone, Copy, Debug)]
pub struct Plot {
    pub at: DVec2,
    pub velocity: DVec2,
    /// Covariance of the place.
    pub spread: DMat2,
}

impl Plot {
    /// Half-axes of the ellipse of the standard deviation in metres, the longer one first, and the direction of the longer one.
    pub fn ellipse(&self) -> ([f64; 2], DVec2) {
        let (a, b, d) = (self.spread.x_axis.x, self.spread.x_axis.y, self.spread.y_axis.y);
        let (mean, root) = ((a + d) / 2.0, ((a - d) / 2.0).hypot(b));
        let long = if b.abs() > 1e-9 * mean.abs() { DVec2::new(mean + root - d, b).normalize_or(DVec2::X) } else if a >= d { DVec2::X } else { DVec2::Y };
        ([mean + root, mean - root].map(|v| v.max(0.0).sqrt()), long)
    }
}

/// State of an estimate: place, velocity, and the logarithm of the distance by which the loudness misleads.
type State = [f64; 5];

/// One estimate, with the weight that it has among the others.
#[derive(Clone, Copy, Debug)]
struct Estimate {
    state: State,
    /// Covariance of the state.
    spread: [State; 5],
    weight: f64,
}

impl Estimate {
    /// Begins at a distance with a standard deviation along the line.
    fn new(heard: &Heard, expected: &Expected, distance: f64, along: f64) -> Estimate {
        let (line, across) = (heard.direction, heard.direction.perp());
        let (at, wide) = (heard.from + line * distance, heard.error * distance);
        let mut spread = [[0.0; 5]; 5];
        for i in 0..2 {
            for j in 0..2 {
                spread[i][j] = line[i] * line[j] * along * along + across[i] * across[j] * wide * wide;
            }
            spread[i + 2][i + 2] = expected.speed * expected.speed;
        }
        spread[4][4] = expected.noise * expected.noise;
        Estimate { state: [at.x, at.y, 0.0, 0.0, 0.0], spread, weight: 1.0 }
    }

    fn at(&self) -> DVec2 {
        DVec2::new(self.state[0], self.state[1])
    }

    /// Moves the source on for some seconds, in which its velocity and its noise may have changed.
    fn pass(&mut self, seconds: f64, [turning, sounding]: [f64; 2]) {
        for i in 0..2 {
            self.state[i] += self.state[i + 2] * seconds;
            for j in 0..5 {
                self.spread[i][j] += self.spread[i + 2][j] * seconds;
            }
        }
        for row in &mut self.spread {
            row[0] += row[2] * seconds;
            row[1] += row[3] * seconds;
        }
        for i in 0..2 {
            let shared = turning * seconds * seconds / 2.0;
            self.spread[i][i] += turning * seconds.powi(3) / 3.0;
            self.spread[i][i + 2] += shared;
            self.spread[i + 2][i] += shared;
            self.spread[i + 2][i + 2] += turning * seconds;
        }
        self.spread[4][4] += sounding * seconds;
    }

    /// Allows for a source that is nearer or farther by a share, goes slower or faster by the same share and is as much fainter or louder than thought, which leaves the directions and the loudness as they are.
    fn rescale(&mut self, heard: &Heard, share: f64) {
        let line = self.at() - heard.from;
        let change: State = [line.x, line.y, self.state[2] - heard.velocity.x, self.state[3] - heard.velocity.y, -1.0].map(|v| v * share);
        for i in 0..5 {
            for j in 0..5 {
                self.spread[i][j] += change[i] * change[j];
            }
        }
    }

    /// Takes in a measured number that depends on the state by the given slopes, and returns how likely its miss was.
    fn learn(&mut self, slopes: State, miss: f64, variance: f64) -> f64 {
        let shares: State = std::array::from_fn(|i| (0..5).map(|j| self.spread[i][j] * slopes[j]).sum());
        let total = (0..5).map(|i| slopes[i] * shares[i]).sum::<f64>() + variance;
        for i in 0..5 {
            self.state[i] += shares[i] / total * miss;
            for j in 0..5 {
                self.spread[i][j] -= shares[i] * shares[j] / total;
            }
        }
        (-0.5 * miss * miss / total).exp() / total.sqrt()
    }

    /// Takes in a direction and then a loudness, and returns how likely both were.
    fn hear(&mut self, heard: &Heard) -> f64 {
        self.turn(heard) * self.range(heard, 1.0)
    }

    /// Takes in a direction.
    fn turn(&mut self, heard: &Heard) -> f64 {
        let line = self.at() - heard.from;
        let turn = line.perp() / square(line);
        self.learn([turn.x, turn.y, 0.0, 0.0, 0.0], wrap(heard.direction.to_angle() - line.to_angle()), heard.error * heard.error)
    }

    /// Takes in a distance, which the loudness of the source misleads fully at 1 and not at all at 0.
    fn range(&mut self, heard: &Heard, misled: f64) -> f64 {
        let line = self.at() - heard.from;
        let fading = line / square(line);
        let miss = heard.distance.ln() - square(line).ln() / 2.0 - self.state[4] * misled;
        self.learn([fading.x, fading.y, 0.0, 0.0, misled], miss, heard.flutter * heard.flutter)
    }
}

/// Square of the length of a line, or of the shortest one with which angles are calculated.
fn square(line: DVec2) -> f64 {
    line.length_squared().max(NEAREST * NEAREST)
}

/// Estimates that begin at different distances and share one opinion about the behavior of the source.
type Estimates = [Estimate; COUNT];

/// Takes in what is heard some seconds after the last time, weighs the estimates anew and returns the logarithm of the likelihood.
fn follow(all: &mut Estimates, heard: &Heard, seconds: f64, behavior: [f64; 2]) -> f64 {
    /// Smallest weight and likelihood, below which numbers would lose their meaning.
    const LEAST: f64 = 1e-30;
    for e in all.iter_mut() {
        let far = e.at().distance(heard.from).clamp(TURNS[0], TURNS[1]) / TURNS[1];
        e.pass(seconds, [behavior[0] * far * far, behavior[1]]);
        e.weight *= e.hear(heard);
    }
    let sum = all.iter().map(|e| e.weight).sum::<f64>().max(LEAST * LEAST);
    all.iter_mut().for_each(|e| e.weight = (e.weight / sum).max(LEAST));
    sum.ln()
}

/// Estimates at all distances after a first sound.
fn begin(heard: &Heard, expected: &Expected) -> Estimates {
    let ratio = (DISTANCES[1] / DISTANCES[0]).powf(1.0 / COUNT as f64);
    let along = (ratio - 1.0) / (ratio + 1.0);
    let mut all = std::array::from_fn(|i| {
        let distance = DISTANCES[0] * ratio.powf(i as f64 + 0.5);
        Estimate::new(heard, expected, distance, distance * along)
    });
    follow(&mut all, heard, 0.0, STEADY);
    all
}

/// Opinion that the source has changed lately.
#[derive(Clone, Debug)]
struct Suspicion {
    all: Estimates,
    /// Logarithm of the likelihood by which it explains what was heard better than the opinion that nothing has changed.
    lead: f64,
    since: f64,
}

/// Source of sound that somebody follows.
#[derive(Clone, Debug)]
pub struct Trace {
    steady: Estimates,
    /// Suspicions in the order of `CHANGES`.
    suspicions: [Suspicion; 3],
    expected: Expected,
    /// Time of the last sound.
    time: f64,
    /// The place was good enough at the last look.
    fixed: bool,
}

impl Trace {
    pub fn new(heard: &Heard, expected: &Expected) -> Trace {
        let steady = begin(heard, expected);
        let suspicion = Suspicion { all: steady, lead: 0.0, since: heard.time };
        Trace { steady, suspicions: std::array::from_fn(|_| suspicion.clone()), expected: *expected, time: heard.time, fixed: false }
    }

    /// Time of the last sound.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Takes in what one of the listeners hears. Reports that arrive a little late count as if they were new.
    pub fn hear(&mut self, heard: &Heard) {
        let seconds = (heard.time - self.time).max(0.0);
        self.time = self.time.max(heard.time);
        let usual = follow(&mut self.steady, heard, seconds, STEADY);
        for (s, behavior) in self.suspicions.iter_mut().zip(CHANGES) {
            s.lead = (s.lead + follow(&mut s.all, heard, seconds, behavior) - usual).max(0.0);
        }
        let ahead = |i: usize| self.suspicions[i].lead - BELIEVED[i];
        let best = (0..CHANGES.len()).max_by(|a, b| ahead(*a).total_cmp(&ahead(*b))).filter(|i| ahead(*i) > 0.0);
        if let Some(best) = best {
            self.steady = self.suspicions[best].all;
            if best == 0 {
                // A wrong distance also looks like a turn of the source.
                self.steady.iter_mut().for_each(|e| e.rescale(heard, MISJUDGED));
            }
        }
        for (i, s) in self.suspicions.iter_mut().enumerate() {
            let begins_anew = i == CHANGES.len() - 1;
            if best == Some(i) || best.is_some() && !begins_anew || s.lead == 0.0 && self.time - s.since > FORGOTTEN[i] {
                let all = if begins_anew { begin(heard, &self.expected) } else { self.steady };
                *s = Suspicion { all, lead: 0.0, since: self.time };
            }
        }
    }

    /// Takes in an echo, whose distance is measured and has nothing to do with the noise of the source. What is known of its movement stays if the echo comes from about where it was expected.
    pub fn locate(&mut self, echo: &Heard) {
        let seconds = (echo.time - self.time).max(0.0);
        self.time = self.time.max(echo.time);
        let place = echo.from + echo.direction * echo.distance;
        let error = echo.distance * echo.error.hypot(echo.flutter);
        for e in &mut self.steady {
            e.pass(seconds, STEADY);
            e.weight *= e.turn(echo) * e.range(echo, 0.0);
        }
        let best = self.steady.iter().max_by(|a, b| a.weight.total_cmp(&b.weight)).copied().filter(|e| e.at().distance(place) < REFUTED * error);
        let known = best.unwrap_or_else(|| Estimate::new(echo, &self.expected, echo.distance, echo.distance * echo.flutter));
        self.steady = [Estimate { weight: 1.0 / COUNT as f64, ..known }; COUNT];
        self.suspicions = std::array::from_fn(|_| Suspicion { all: self.steady, lead: 0.0, since: self.time });
    }

    /// Where the source is expected at a time that does not lie before the last sound.
    pub fn plot(&self, time: f64) -> Plot {
        let seconds = (time - self.time).max(0.0);
        let suspected = self.suspicions.iter().zip(DOUBT).flat_map(|(s, share)| s.all.iter().map(move |e| (e, e.weight * share * (s.lead.exp() - 1.0))));
        let all: Vec<(Estimate, f64)> = self
            .steady
            .iter()
            .map(|e| (e, e.weight))
            .chain(suspected)
            .map(|(e, weight)| {
                let mut later = *e;
                later.pass(seconds, SILENT);
                (later, weight)
            })
            .collect();
        let sum: f64 = all.iter().map(|a| a.1).sum();
        let mean = |value: &dyn Fn(&Estimate) -> DVec2| all.iter().map(|(e, w)| value(e) * (w / sum)).sum::<DVec2>();
        let (at, velocity) = (mean(&|e| e.at()), mean(&|e| DVec2::new(e.state[2], e.state[3])));
        let mut spread = DMat2::ZERO;
        for (e, weight) in &all {
            let (apart, own) = (e.at() - at, &e.spread);
            spread += (DMat2::from_cols_array(&[own[0][0], own[0][1], own[1][0], own[1][1]]) + DMat2::from_cols(apart * apart.x, apart * apart.y)) * (weight / sum);
        }
        Plot { at, velocity, spread }
    }

    /// Logarithm of the distance by which the loudness misleads, which tells how much quieter than expected the source is, and its standard deviation.
    pub fn misleads(&self) -> [f64; 2] {
        let sum: f64 = self.steady.iter().map(|e| e.weight).sum();
        let mean: f64 = self.steady.iter().map(|e| e.state[4] * e.weight / sum).sum();
        let variance: f64 = self.steady.iter().map(|e| (e.spread[4][4] + (e.state[4] - mean).powi(2)) * e.weight / sum).sum();
        [mean, variance.sqrt()]
    }

    /// The plot if it is good enough for somebody at a place to act on it.
    pub fn fix(&mut self, from: DVec2, time: f64) -> Option<Plot> {
        let plot = self.plot(time);
        let limit = FIX[0].max(FIX[1] * plot.at.distance(from)) * if self.fixed { KEEP } else { 1.0 };
        self.fixed = plot.ellipse().0[0] < limit;
        self.fixed.then_some(plot)
    }

    /// Whether the last call of `fix` found the plot good enough.
    pub fn is_fixed(&self) -> bool {
        self.fixed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::Random;

    const KNOT: f64 = 0.514_444;
    const PERIOD: f64 = 2.0;
    const SEEDS: u64 = 60;
    const SHIP: Expected = Expected { speed: 5.0, noise: 0.75 };

    /// Way of a unit: its start in kilometres to the east and to the north, and from which minute it has which heading in degrees and speed in knots.
    #[derive(Clone)]
    struct Way(DVec2, Vec<(f64, f64, f64)>);

    impl Way {
        fn straight(east: f64, north: f64, heading: f64, speed: f64) -> Way {
            Way(DVec2::new(east, north), vec![(0.0, heading, speed)])
        }

        /// Turns from one heading to the other and back after equal numbers of minutes.
        fn zigzag([first, second]: [f64; 2], speed: f64, minutes: f64) -> Way {
            Way(DVec2::ZERO, (0..200).map(|i| (i as f64 * minutes, if i % 2 == 0 { first } else { second }, speed)).collect())
        }

        fn at(&self, seconds: f64) -> DVec2 {
            let mut at = DVec2::new(self.0.x, -self.0.y) * 1000.0;
            for (i, (from, heading, speed)) in self.1.iter().enumerate() {
                let until = self.1.get(i + 1).map_or(f64::INFINITY, |next| next.0 * 60.0).min(seconds);
                let (sin, cos) = heading.to_radians().sin_cos();
                at += DVec2::new(sin, -cos) * speed * KNOT * (until - from * 60.0).max(0.0);
            }
            at
        }
    }

    struct Case {
        listeners: Vec<Way>,
        source: Way,
        expected: Expected,
        /// Minute from which the source is louder by a factor.
        louder: (f64, f64),
        /// Standard deviation of the directions in degrees.
        error: f64,
        minutes: f64,
    }

    impl Case {
        fn new(listeners: Vec<Way>, source: Way, minutes: f64) -> Case {
            Case { listeners, source, expected: SHIP, louder: (0.0, 1.0), error: 1.5, minutes }
        }
    }

    /// What one run shows at one moment.
    struct Moment {
        seconds: f64,
        /// Error of the place, and the true and the estimated distance from the first listener.
        miss: f64,
        distance: f64,
        guess: f64,
        long: f64,
        /// The ellipse that contains 95 % of all places contains the source.
        inside: bool,
        fixed: bool,
    }

    /// Listens to a source whose noise is not the expected one, and looks at the trace in regular intervals.
    fn listen(case: &Case, seed: u64) -> Vec<Moment> {
        let mut random = Random::new(seed);
        let strange = (case.expected.noise * random.normal()).exp();
        let mut trace: Option<Trace> = None;
        (0..=(case.minutes * 60.0 / PERIOD) as usize)
            .map(|i| {
                let time = i as f64 * PERIOD;
                let source = case.source.at(time);
                let louder = if time >= case.louder.0 * 60.0 { case.louder.1 } else { 1.0 };
                for listener in &case.listeners {
                    let from = listener.at(time);
                    let line = source - from;
                    let error = case.error.to_radians();
                    let direction = DVec2::from_angle(line.to_angle() + error * random.normal());
                    let heard = Heard { time, from, velocity: listener.at(time + 1.0) - from, direction, error, distance: line.length() * strange * (0.2 * random.normal()).exp() / f64::sqrt(louder), flutter: 0.2 };
                    match &mut trace {
                        Some(t) => t.hear(&heard),
                        None => trace = Some(Trace::new(&heard, &case.expected)),
                    }
                }
                let (trace, own) = (trace.as_mut().unwrap(), case.listeners[0].at(time));
                let plot = trace.plot(time);
                let off = source - plot.at;
                Moment { seconds: time, miss: off.length(), distance: own.distance(source), guess: own.distance(plot.at), long: plot.ellipse().0[0], inside: off.dot(plot.spread.inverse() * off) < 6.0, fixed: trace.fix(own, time).is_some() }
            })
            .collect()
    }

    fn middle(mut values: Vec<f64>) -> f64 {
        values.sort_by(f64::total_cmp);
        values[values.len() / 2]
    }

    fn runs(case: &Case) -> Vec<Vec<Moment>> {
        (0..SEEDS).map(|seed| listen(case, seed)).collect()
    }

    /// Minute of the first fix of every run that has one.
    fn fixes(runs: &[Vec<Moment>]) -> Vec<f64> {
        runs.iter().filter_map(|r| r.iter().find(|m| m.fixed)).map(|m| m.seconds / 60.0).collect()
    }

    /// Share of the moments with a fix from a minute on at which the ellipse contains the source.
    fn honest(runs: &[Vec<Moment>], from: f64) -> f64 {
        let judged: Vec<&Moment> = runs.iter().flatten().filter(|m| m.fixed && m.seconds >= from * 60.0).collect();
        judged.iter().filter(|m| m.inside).count() as f64 / judged.len().max(1) as f64
    }

    /// Error at the end as a share of the distance, in half of the runs at most.
    fn end(runs: &[Vec<Moment>]) -> f64 {
        middle(runs.iter().map(|r| r.last().unwrap()).map(|m| m.miss / m.distance).collect())
    }

    #[test]
    fn going_straight_leaves_the_distance_open() {
        let source = || Way::straight(0.0, 8.0, 120.0, 10.0);
        for (name, listener) in [("across", Way::straight(0.0, 0.0, 90.0, 6.0)), ("toward it", Way::straight(0.0, 0.0, 0.0, 6.0)), ("at rest", Way::straight(0.0, 0.0, 0.0, 0.0))] {
            let all = runs(&Case::new(vec![listener], source(), 15.0));
            let open = middle(all.iter().map(|r| r.last().unwrap()).map(|m| m.long / m.distance).collect());
            assert!(fixes(&all).len() <= 1 && open > 0.25, "{name}: {} fixes, half-axis {open:.2} of the distance", fixes(&all).len());
        }
    }

    #[test]
    fn a_turn_closes_the_distance() {
        for (north, latest) in [(4.0, 4.5), (8.0, 6.0), (14.0, 9.0)] {
            let listener = Way(DVec2::ZERO, vec![(0.0, 90.0, 6.0), (3.0, 270.0, 6.0)]);
            let all = runs(&Case::new(vec![listener], Way::straight(0.0, north, 120.0, 10.0), 15.0));
            let found = fixes(&all);
            let early = found.iter().filter(|m| **m < 3.0).count();
            assert!(found.len() as u64 * 100 >= SEEDS * 95 && early <= 1, "{north} km: {} of {SEEDS} fixes, {early} before the turn", found.len());
            assert!(middle(found.clone()) < latest, "{north} km: after {:.1} min", middle(found));
            assert!(end(&all) < 0.1, "{north} km: {:.2} of the distance", end(&all));
            assert!(honest(&all, 0.0) > 0.9, "{north} km: {:.2} inside of the ellipse", honest(&all, 0.0));
        }
    }

    #[test]
    fn precise_directions_tell_the_distance_no_later() {
        for error in [0.2, 0.5, 1.0] {
            let listener = Way(DVec2::ZERO, vec![(0.0, 90.0, 10.0), (3.0, 270.0, 10.0)]);
            let all = runs(&Case { error, ..Case::new(vec![listener], Way::straight(0.0, 7.0, 120.0, 9.0), 12.0) });
            let found = fixes(&all);
            assert!(found.len() as u64 == SEEDS && middle(found.clone()) < 4.5, "{error} degrees: {} of {SEEDS} fixes after {:.1} min", found.len(), middle(found));
            assert!(end(&all) < 0.05 && honest(&all, 0.0) > 0.9, "{error} degrees: {:.2} of the distance, {:.2} inside of the ellipse", end(&all), honest(&all, 0.0));
        }
    }

    #[test]
    fn places_are_not_pulled_toward_the_listener() {
        for (heading, speed) in [(120.0, 10.0), (0.0, 12.0), (200.0, 8.0), (90.0, 0.0)] {
            let all = runs(&Case::new(vec![Way::zigzag([60.0, 300.0], 8.0, 3.0)], Way::straight(0.0, 8.0, heading, speed), 15.0));
            let off = |m: &Moment| (m.guess - m.distance) / m.distance;
            let first: Vec<f64> = all.iter().filter_map(|r| r.iter().find(|m| m.fixed)).map(off).collect();
            let last: Vec<f64> = all.iter().map(|r| off(r.last().unwrap())).collect();
            for (name, values) in [("first fix", first), ("end", last)] {
                let mean = values.iter().sum::<f64>() / values.len() as f64;
                assert!(values.len() as u64 * 100 >= SEEDS * 90 && mean.abs() < 0.1, "course {heading}, {name}: {mean:+.3} of the distance in {} runs", values.len());
            }
        }
    }

    #[test]
    fn two_listeners_need_no_turn() {
        let listeners = vec![Way::straight(0.0, 0.0, 0.0, 6.0), Way::straight(5.0, 0.0, 0.0, 6.0)];
        let all = runs(&Case::new(listeners, Way::straight(0.0, 8.0, 120.0, 10.0), 3.0));
        assert!(fixes(&all).len() as u64 == SEEDS && middle(fixes(&all)) < 0.5, "{:?}", fixes(&all));
        assert!(end(&all) < 0.03 && honest(&all, 0.0) > 0.85, "{:.3}, {:.2}", end(&all), honest(&all, 0.0));
    }

    #[test]
    fn a_source_that_turns_is_found_again() {
        for heading in [180.0, 0.0, 270.0] {
            let source = Way(DVec2::new(0.0, 6.0), vec![(0.0, 90.0, 12.0), (6.0, heading, 12.0)]);
            let all = runs(&Case::new(vec![Way::zigzag([60.0, 300.0], 8.0, 2.0)], source, 16.0));
            assert!(end(&all) < 0.12, "toward {heading}: {:.2} of the distance", end(&all));
            assert!(honest(&all, 10.0) > 0.7, "toward {heading}: {:.2} inside of the ellipse", honest(&all, 10.0));
        }
    }

    #[test]
    fn a_sudden_change_of_the_loudness_does_not_move_a_source() {
        for louder in [0.09, 6.0] {
            let source = Way::straight(0.0, 6.0, 90.0, 6.0);
            let quiet = Case::new(vec![Way::zigzag([60.0, 300.0], 8.0, 2.0)], source, 14.0);
            let changed = Case { louder: (8.0, louder), ..Case::new(quiet.listeners.clone(), quiet.source.clone(), 14.0) };
            let [quiet, changed] = [quiet, changed].map(|c| runs(&c));
            assert!(end(&changed) < 1.5 * end(&quiet) + 0.02, "{louder} times: {:.3} instead of {:.3}", end(&changed), end(&quiet));
            assert!(honest(&changed, 8.0) > 0.85, "{louder} times: {:.2}", honest(&changed, 8.0));
        }
    }

    #[test]
    fn a_known_noise_tells_the_distance_of_a_torpedo_at_once() {
        let case = Case { expected: Expected { speed: 15.0, noise: 0.1 }, ..Case::new(vec![Way::straight(0.0, 0.0, 90.0, 5.0)], Way::straight(0.0, 6.0, 180.0, 50.0), 3.0) };
        let all = runs(&case);
        assert!(fixes(&all).len() as u64 == SEEDS && middle(fixes(&all)) < 0.5, "{:?}", fixes(&all));
        let late: Vec<f64> = all.iter().flat_map(|r| r.iter().filter(|m| m.seconds >= 60.0)).map(|m| m.miss).collect();
        assert!(middle(late.clone()) < 500.0, "{:.0} m", middle(late));
    }

    #[test]
    fn hours_of_listening_stay_sound() {
        let circle = |minutes: f64| Way(DVec2::new(0.0, 6.0), (0..200).map(|i| (i as f64 * minutes, i as f64 * 20.0, 6.0)).collect());
        let case = Case::new(vec![Way::zigzag([60.0, 240.0], 6.0, 2.0)], circle(1.5), 240.0);
        let all: Vec<Vec<Moment>> = (0..8).map(|seed| listen(&case, seed)).collect();
        assert!(all.iter().flatten().all(|m| m.miss.is_finite() && m.long.is_finite()), "numbers lose their meaning");
        let late = middle(all.iter().flatten().filter(|m| m.seconds > 7200.0).map(|m| m.miss / m.distance).collect());
        assert!(late < 0.2 && honest(&all, 120.0) > 0.75, "{late:.2} of the distance, {:.2} inside of the ellipse", honest(&all, 120.0));
    }

    #[test]
    fn a_source_that_turns_does_not_deceive_a_listener_that_goes_straight() {
        let circle = Way(DVec2::new(0.0, 6.0), (0..60).map(|i| (i as f64 * 2.0, i as f64 * 30.0, 7.0)).collect());
        let zigzag = Way(DVec2::new(-5.0, 8.0), Way::zigzag([60.0, 120.0], 14.0, 4.0).1);
        for (name, source) in [("circle", circle), ("zigzag", zigzag)] {
            let found = fixes(&runs(&Case::new(vec![Way::straight(0.0, 0.0, 90.0, 5.0)], source, 60.0)));
            assert!(found.len() as u64 * 100 <= SEEDS * 8, "{name}: {} fixes in {SEEDS} runs", found.len());
        }
    }

    #[test]
    fn places_grow_vague_in_silence() {
        let case = Case::new(vec![Way::zigzag([60.0, 300.0], 8.0, 2.0)], Way::straight(0.0, 5.0, 90.0, 8.0), 10.0);
        let mut random = Random::new(3);
        let mut trace: Option<Trace> = None;
        for i in 0..300 {
            let (time, from) = (i as f64 * PERIOD, case.listeners[0].at(i as f64 * PERIOD));
            let line = case.source.at(time) - from;
            let heard = Heard { time, from, velocity: case.listeners[0].at(time + 1.0) - from, direction: DVec2::from_angle(line.to_angle() + 0.02 * random.normal()), error: 0.02, distance: line.length(), flutter: 0.2 };
            match &mut trace {
                Some(t) => t.hear(&heard),
                None => trace = Some(Trace::new(&heard, &SHIP)),
            }
        }
        let mut trace = trace.unwrap();
        let (now, own) = (trace.time(), case.listeners[0].at(600.0));
        assert!(trace.fix(own, now).is_some());
        let axis = |t: &Trace, later: f64| t.plot(now + later).ellipse().0[0];
        assert!(axis(&trace, 300.0) > 1.5 * axis(&trace, 0.0), "{:.0} m and {:.0} m", axis(&trace, 0.0), axis(&trace, 300.0));
        assert!(trace.plot(now + 300.0).at.distance(case.source.at(900.0)) < 3.0 * axis(&trace, 300.0), "it goes on along its course");
        assert!(trace.fix(own, now + 1800.0).is_none(), "nobody acts on a place that is half an hour old");
    }

    #[test]
    fn an_echo_tells_the_place_at_once() {
        for north in [2.0, 4.0, 12.0] {
            let (listener, source) = (Way::straight(0.0, 0.0, 90.0, 6.0), Way::straight(0.0, north, 120.0, 10.0));
            for seed in 0..20 {
                let mut random = Random::new(seed);
                let mut listen = |time: f64, distance: f64, flutter: f64| {
                    let (from, error) = (listener.at(time), 0.02);
                    let line = source.at(time) - from;
                    Heard { time, from, velocity: DVec2::ZERO, direction: DVec2::from_angle(line.to_angle() + error * random.normal()), error, distance: line.length() * distance * (flutter * random.normal()).exp(), flutter }
                };
                // The source is far louder than expected and seems to be near.
                let mut trace = Trace::new(&listen(0.0, 0.3, 0.2), &SHIP);
                (1..30).for_each(|i| trace.hear(&listen(i as f64 * 2.0, 0.3, 0.2)));
                assert!(trace.fix(listener.at(60.0), 60.0).is_none());
                for time in [60.0, 70.0, 80.0] {
                    trace.locate(&listen(time, 1.0, 0.02));
                    let plot = trace.fix(listener.at(time), time).expect("an echo is a fix");
                    let miss = plot.at.distance(source.at(time));
                    assert!(miss < 0.12 * north * 1000.0, "{miss:.0} m at {north} km");
                }
                // Several echoes also tell the course, and listening goes on from there.
                (41..100).for_each(|i| trace.hear(&listen(i as f64 * 2.0, 0.3, 0.2)));
                assert!(trace.plot(200.0).at.distance(source.at(200.0)) < 0.3 * north * 1000.0 + 300.0);
            }
        }
    }

    #[test]
    fn ellipses_have_axes() {
        let plot = |spread: [f64; 4]| Plot { at: DVec2::ZERO, velocity: DVec2::ZERO, spread: DMat2::from_cols_array(&spread) };
        assert_eq!(plot([9.0, 0.0, 0.0, 4.0]).ellipse(), ([3.0, 2.0], DVec2::X));
        assert_eq!(plot([4.0, 0.0, 0.0, 9.0]).ellipse(), ([3.0, 2.0], DVec2::Y));
        let ([long, short], direction) = plot([5.0, 4.0, 4.0, 5.0]).ellipse();
        assert!((long - 3.0).abs() < 1e-9 && (short - 1.0).abs() < 1e-9 && direction.abs_diff_eq(DVec2::splat(0.5f64.sqrt()), 1e-9));
    }
}
