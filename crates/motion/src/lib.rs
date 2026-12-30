//! Springs that can be interrupted at any moment without a jump, and the motion
//! tokens the shell is built from. No OS code.

use std::time::{Duration, Instant};

/// A mass-1 spring. `omega` is the undamped angular frequency in rad/s, `zeta` the damping ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(omega: f32, zeta: f32) -> Self {
        Self { omega, zeta }
    }

    /// What Windows calls the period of a spring animation. Despite the name it is not the time of
    /// one oscillation but the inverse of the angular frequency (measured, not documented).
    pub fn period(&self) -> Duration {
        Duration::from_secs_f32(1.0 / self.omega)
    }

    /// Position and velocity `t` seconds after starting at `x0` with velocity `v0`.
    pub fn sample(&self, x0: f32, v0: f32, target: f32, t: f32) -> (f32, f32) {
        let (w, z, d) = (self.omega, self.zeta, x0 - target);
        if t <= 0.0 {
            return (x0, v0);
        }
        if (z - 1.0).abs() < 1e-3 {
            let c = v0 + w * d;
            let e = (-w * t).exp();
            return (target + (d + c * t) * e, (c - w * (d + c * t)) * e);
        }
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * t).exp();
            let b = (v0 + z * w * d) / wd;
            let (s, c) = (wd * t).sin_cos();
            let x = e * (d * c + b * s);
            let v = -z * w * x + e * wd * (b * c - d * s);
            return (target + x, v);
        }
        let q = w * (z * z - 1.0).sqrt();
        let (r1, r2) = (-z * w + q, -z * w - q);
        let c2 = (v0 - r1 * d) / (r2 - r1);
        let c1 = d - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (target + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }

    /// Time until the envelope is within `eps` of the travelled distance.
    pub fn settle(&self, eps: f32) -> f32 {
        let decay = if self.zeta <= 1.0 { self.zeta * self.omega } else { self.omega * (self.zeta - (self.zeta * self.zeta - 1.0).sqrt()) };
        -eps.ln() / decay
    }

    pub fn overshoot(&self) -> f32 {
        if self.zeta >= 1.0 {
            0.0
        } else {
            (-self.zeta * std::f32::consts::PI / (1.0 - self.zeta * self.zeta).sqrt()).exp()
        }
    }
}

/// A value on a spring. Mirrors what the compositor runs, so a new target can start
/// from the exact position and velocity on screen.
#[derive(Clone, Copy, Debug)]
pub struct Animated {
    pub spring: Spring,
    from: f32,
    velocity: f32,
    target: f32,
    start: Instant,
    instant: bool,
}

impl Animated {
    pub fn new(value: f32) -> Self {
        Self { spring: Spring::new(15.0, 1.0), from: value, velocity: 0.0, target: value, start: Instant::now(), instant: true }
    }
    pub fn target(&self) -> f32 {
        self.target
    }
    pub fn at(&self, now: Instant) -> (f32, f32) {
        if self.instant {
            return (self.target, 0.0);
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        if t > self.spring.settle(0.0005) {
            return (self.target, 0.0);
        }
        self.spring.sample(self.from, self.velocity, self.target, t)
    }
    pub fn value(&self, now: Instant) -> f32 {
        self.at(now).0
    }
    /// How long until it is within `eps` of its target and stays there.
    pub fn left(&self, now: Instant, eps: f32) -> Duration {
        if self.settled(now) {
            return Duration::ZERO;
        }
        let gone = now.saturating_duration_since(self.start).as_secs_f32();
        const STEP: f32 = 0.004;
        let steps = ((self.spring.settle(0.0005) - gone) / STEP).max(0.0) as u32;
        let far = |i: &u32| (self.spring.sample(self.from, self.velocity, self.target, gone + *i as f32 * STEP).0 - self.target).abs() > eps;
        (0..=steps).rev().find(far).map_or(Duration::ZERO, |i| Duration::from_secs_f32((i + 1) as f32 * STEP))
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.instant || now.saturating_duration_since(self.start).as_secs_f32() > self.spring.settle(0.0005)
    }
    /// The same movement, `by` further on.
    pub fn shifted(self, by: f32) -> Self {
        Self { from: self.from + by, target: self.target + by, ..self }
    }
    pub fn set(&mut self, value: f32) {
        *self = Self { target: value, from: value, velocity: 0.0, instant: true, ..*self };
    }
    /// Head for `target`, keeping position and velocity. Returns the starting velocity.
    pub fn go(&mut self, now: Instant, target: f32, spring: Option<Spring>) -> f32 {
        let Some(spring) = spring else {
            self.set(target);
            return 0.0;
        };
        let (x, v) = self.at(now);
        *self = Self { spring, from: x, velocity: v, target, start: now, instant: (x - target).abs() < 1e-4 && v.abs() < 1e-3 };
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Springy,
    Calm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Speed {
    Relaxed,
    #[default]
    Normal,
    Snappy,
}

/// A push on top of a spring. Two springs set out for a point `by` of the way off, and what counts is how
/// far `lead` is ahead of `trail`: nothing at first, nothing in the end, and a swell in between. Unlike a
/// drawn curve it can be cut short or turned round at any moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Push {
    pub by: f32,
    pub lead: Spring,
    pub trail: Spring,
}

/// How a number gets to its target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Path {
    pub main: Option<Spring>,
    pub push: Option<Push>,
}

/// How a shape gets to its target: one path for what happens across, one for what happens up and down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pair {
    pub across: Path,
    pub down: Path,
    /// The whole shape comes away from its edge while it grows, and towards it while it shrinks,
    /// by a part of the way its height goes.
    pub heave: Option<Push>,
}
impl Pair {
    pub fn blend(self, original: Option<Spring>, amount: f32) -> Self {
        if amount <= 0.0 {
            return original.into();
        }
        if amount >= 1.0 {
            return self;
        }
        let scale = |mut p: Push| {
            p.by *= amount;
            p
        };
        let path = |p: Path| Path { main: original.zip(p.main).map(|(a, b)| Spring::new(a.omega + (b.omega - a.omega) * amount, a.zeta + (b.zeta - a.zeta) * amount)), push: p.push.map(scale) };
        Self { across: path(self.across), down: path(self.down), heave: self.heave.map(scale) }
    }
}
impl From<Option<Spring>> for Pair {
    fn from(main: Option<Spring>) -> Self {
        let p = Path { main, push: None };
        Pair { across: p, down: p, heave: None }
    }
}

/// A number on a `Path`: where it is, is `main + lead - trail`.
#[derive(Clone, Copy, Debug)]
pub struct Moving {
    pub main: Animated,
    pub lead: Animated,
    pub trail: Animated,
}

impl Moving {
    pub fn new(value: f32) -> Self {
        Self { main: Animated::new(value), lead: Animated::new(0.0), trail: Animated::new(0.0) }
    }
    pub fn target(&self) -> f32 {
        self.main.target()
    }
    pub fn at(&self, now: Instant) -> (f32, f32) {
        let [m, l, t] = [self.main, self.lead, self.trail].map(|a| a.at(now));
        (m.0 + l.0 - t.0, m.1 + l.1 - t.1)
    }
    pub fn value(&self, now: Instant) -> f32 {
        self.at(now).0
    }
    pub fn left(&self, now: Instant, eps: f32) -> Duration {
        self.main.left(now, eps).max(self.lead.left(now, eps)).max(self.trail.left(now, eps))
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.main.settled(now) && self.lead.settled(now) && self.trail.settled(now)
    }
    /// Head for `target`, keeping position and velocity. A push still under way dies down by itself.
    pub fn go(&mut self, now: Instant, target: f32, path: Path) {
        let way = target - self.value(now);
        self.main.go(now, target, path.main);
        match path.push {
            Some(p) => self.push(now, p, way),
            None if path.main.is_none() => {
                self.lead.set(0.0);
                self.trail.set(0.0);
            }
            None => {}
        }
    }
    pub fn push(&mut self, now: Instant, p: Push, way: f32) {
        if self.lead.settled(now) && self.trail.settled(now) {
            self.lead.set(0.0);
            self.trail.set(0.0);
        }
        let to = self.lead.target() + p.by * way;
        self.lead.go(now, to, Some(p.lead));
        self.trail.go(now, to, Some(p.trail));
    }
}

/// What a side does on a way of `way`, as three springs (see `Push`), and by how much of the way it goes
/// past its end.
struct Gait {
    way: f32,
    past: f32,
    main: (f32, f32),
    by: f32,
    lead: (f32, f32),
    trail: (f32, f32),
}
// Fitted to a drawing in which 340 x 62 opens to 552 x 424 and closes again.
const OPEN_ACROSS: Gait = Gait { way: 212.0, past: 0.068, main: (13.75, 0.73), by: 0.42, lead: (60.0, 0.93), trail: (12.1, 0.92) };
const OPEN_DOWN: Gait = Gait { way: 362.0, past: 0.033, main: (15.0, 0.61), by: -0.29, lead: (14.7, 0.41), trail: (58.0, 1.0) };

/// Three springs in a row: main, by, lead, trail.
type Springs = [f32; 7];
/// What a side does when it closes. It sets out gently, picks up speed evenly and drops, on every way the
/// same. More damping would spoil just that, so there is a second set for less of a swing: `firm`.
struct Drop {
    way: f32,
    past: f32,
    /// The part of the swing that is left with `firm`.
    left: f32,
    full: Springs,
    firm: Springs,
}
const CLOSE_ACROSS: Drop = Drop { way: 212.0, past: 0.0685, left: 0.56, full: [60.0, 0.6, -1.2, 57.65, 0.5, 20.9, 0.67], firm: [72.5, 0.45, -1.35, 66.28, 0.46, 23.98, 0.75] };
const CLOSE_DOWN: Drop = Drop { way: 362.0, past: 0.0366, left: 0.43, full: [42.28, 0.73, 0.79, 15.02, 0.7, 48.19, 0.5], firm: [50.73, 0.46, 1.12, 19.24, 0.82, 50.56, 0.4] };

impl Drop {
    /// How much of the drawn swing it may have on this way: all of it, or what the island at the end can take.
    fn swing(&self, way: f32, end: f32) -> f32 {
        ((0.235 * end).min(17.0) / (self.past * way.abs()).max(0.01)).min(1.0)
    }
}
impl Gait {
    /// The shorter way is a little quicker, but a longer one never slower than drawn: that feels heavy.
    fn pace(&self, way: f32) -> f32 {
        pace(self.way, way)
    }
}
fn pace(drawn: f32, way: f32) -> f32 {
    (drawn / way.abs().max(1.0)).powf(0.225).clamp(1.0, 1.18)
}

/// Every duration and spring in the shell comes from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Motion {
    pub style: Style,
    pub speed: Speed,
    /// No animations are wanted: everything arrives at once.
    pub reduced: bool,
}

impl Motion {
    fn k(&self) -> f32 {
        match self.speed {
            Speed::Relaxed => 0.72,
            Speed::Normal => 1.0,
            Speed::Snappy => 1.4,
        }
    }
    fn spring(&self, omega: f32, zeta: f32) -> Option<Spring> {
        if self.reduced {
            return None;
        }
        let zeta = if self.style == Style::Calm { 1.0 } else { zeta };
        Some(Spring::new(omega * self.k(), zeta))
    }
    fn time(&self, ms: f32) -> Duration {
        if self.reduced {
            Duration::ZERO
        } else {
            Duration::from_secs_f32(ms / 1000.0 / self.k())
        }
    }
    /// The pill growing into a panel, an island opening.
    pub fn panel(&self) -> Option<Spring> {
        self.spring(15.0, 0.78)
    }
    /// An island opening. Each side gets a path for the way it has to go, in units of the interface: all
    /// take about the same time, and none swings far past its end, so a large panel does not wobble.
    pub fn open(&self, across: f32, down: f32) -> Pair {
        let heave = self.heave(0.0868, OPEN_DOWN.pace(down), down, (11.0, 0.5), (13.0, 1.0));
        Pair { across: self.path(&OPEN_ACROSS, across, 14.5), down: self.path(&OPEN_DOWN, down, 14.5), heave }
    }
    /// An island closing: the way each side has to go, and how large it is in the end. It sets out
    /// gently, drops below its size and comes back, but never by so much that a flat island would vanish.
    pub fn close(&self, across: (f32, f32), down: (f32, f32)) -> Pair {
        let heave = self.heave(0.0343, pace(CLOSE_DOWN.way, down.0), down.0, (12.0, 0.5), (13.0, 1.0));
        // A wide panel that ends in a narrow island must not swing as far as one side does at the least.
        let wide = CLOSE_ACROSS.swing(across.0, across.1) < CLOSE_ACROSS.left;
        let side = |d: &Drop, (way, end)| self.drop(d, way, end);
        Pair { across: side(if wide { &CLOSE_DOWN } else { &CLOSE_ACROSS }, across), down: side(&CLOSE_DOWN, down), heave }
    }
    fn drop(&self, d: &Drop, way: f32, end: f32) -> Path {
        let pace = pace(d.way, way);
        if self.style == Style::Calm {
            return Path { main: self.spring(19.0 * pace, 1.0), push: None };
        }
        let firm = ((1.0 - d.swing(way, end)) / (1.0 - d.left)).clamp(0.0, 1.0);
        let n: Springs = std::array::from_fn(|i| d.full[i] + (d.firm[i] - d.full[i]) * firm);
        let on = |i: usize| self.spring(n[i] * pace, n[i + 1]);
        let push = on(3).zip(on(5)).map(|(lead, trail)| Push { by: n[2], lead, trail });
        Path { main: on(0), push }
    }
    /// `most` is how far it may go past its end.
    fn path(&self, g: &Gait, way: f32, most: f32) -> Path {
        let mut pace = g.pace(way);
        if self.style == Style::Calm {
            return Path { main: self.spring(19.0 * pace, 1.0), push: None };
        }
        // More damping on all three takes the swing out and leaves the rest of the movement as it is.
        let loose = (most / (g.past * way.abs()).max(0.01)).min(1.0).sqrt();
        // Damping also drags out the end. Make up for that.
        pace *= 1.0 + 0.4 * (1.0 - loose);
        let on = |(omega, zeta): (f32, f32)| self.spring(omega * pace, 1.0 - (1.0 - zeta) * loose);
        let push = on(g.lead).zip(on(g.trail)).map(|(lead, trail)| Push { by: g.by, lead, trail });
        Path { main: on(g.main), push }
    }
    /// `by` of the way, but never more than drawn: an island moves by the same part of its own height, 46
    /// instead of 62, however large its panel is.
    fn heave(&self, by: f32, pace: f32, way: f32, lead: (f32, f32), trail: (f32, f32)) -> Option<Push> {
        if self.style == Style::Calm {
            return None;
        }
        let by = by * (362.0 / way.abs().max(1.0)).min(1.0);
        let (lead, trail) = self.spring(lead.0 * pace, lead.1).zip(self.spring(trail.0 * pace, trail.1))?;
        Some(Push { by, lead, trail })
    }
    /// Shrinking back never overshoots: a bounce on the way out reads as a glitch.
    pub fn retreat(&self) -> Option<Spring> {
        self.spring(19.0, 1.0)
    }
    /// Selection rings, dragged things finding their place, icon magnification.
    pub fn follow(&self) -> Option<Spring> {
        self.spring(22.0, 0.82)
    }
    /// One line of a song giving way to the next: slow enough to be seen, done long before the one after it.
    pub fn verse(&self) -> (Option<Spring>, Duration) {
        (self.spring(11.0, 0.85), self.time(240.0))
    }
    /// What is in an island makes way for what is in its panel, and comes back.
    pub fn slide(&self) -> Option<Spring> {
        self.spring(22.0, 0.85)
    }
    pub fn content_in(&self) -> Duration {
        self.time(150.0)
    }
    pub fn content_out(&self) -> Duration {
        self.time(80.0)
    }
    pub fn popover(&self) -> Duration {
        self.time(140.0)
    }
    /// Coming over the edge of the screen. `near` is 1 at the pointer and falls to 0 far from it:
    /// what is close swings the most, so the bar looks fullest where the pointer is.
    pub fn emerge(&self, near: f32) -> Option<Spring> {
        self.spring(23.0 + 4.0 * near, 0.78 - 0.24 * near)
    }
    /// Going back over it.
    pub fn sink(&self) -> Option<Spring> {
        self.spring(18.0, 1.0)
    }
    /// The run-up before that: how fast it sets out the other way, as a part of the whole way each second. With the spring it
    /// gets faster, so it goes equally far back at any speed. What is close to the pointer goes further, and nothing where
    /// it is to be calm.
    pub fn run_up(&self, near: f32) -> Option<f32> {
        self.sink().filter(|_| self.style != Style::Calm).map(|s| s.omega * (0.36 + 0.22 * near))
    }
    /// How long that can be seen.
    pub fn sinking(&self) -> Duration {
        self.time(260.0)
    }
    /// When the wave that starts at the pointer gets `far` away from it.
    pub fn wave(&self, far: f32) -> Duration {
        self.time((far / 8.0).clamp(0.0, 120.0))
    }
    /// Something small that was let go, or has just appeared.
    pub fn bounce(&self) -> Option<Spring> {
        self.spring(25.0, 0.42)
    }
    /// What hangs on the pointer swings back.
    pub fn swing(&self) -> Option<Spring> {
        self.spring(13.0, 0.5)
    }
    /// One hop of an icon, from the ground to the ground.
    pub fn hop(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(520.0)
        }
    }
    /// Light spreading from a click.
    pub fn bloom(&self) -> Duration {
        self.time(420.0)
    }
    /// A picture on its way across the screen; not at all for those who like it calm.
    pub fn flight(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(560.0)
        }
    }
    /// Hover and press feedback drawn by the app itself.
    pub fn feedback(&self) -> Option<Spring> {
        self.spring(32.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_and_overshoots_as_configured() {
        let s = Spring::new(15.0, 0.7);
        let peak = (0..2000).map(|i| s.sample(0.0, 0.0, 1.0, i as f32 / 1000.0).0).fold(0.0, f32::max);
        assert!((peak - 1.0 - s.overshoot()).abs() < 1e-3);
        assert!((s.sample(0.0, 0.0, 1.0, 3.0).0 - 1.0).abs() < 1e-4);
    }

    #[test]
    fn leaving_can_be_seen() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Default::default() };
            let gone = |part: f32| m.sink().unwrap().sample(0.0, 0.0, 1.0, m.sinking().as_secs_f32() * part).0;
            assert!(gone(0.2) < 0.4 && gone(1.0) > 0.9, "{speed:?}: {} {}", gone(0.2), gone(1.0));
        }
    }

    /// Every millisecond of a number that goes from `from` to `to`.
    fn run(from: f32, to: f32, p: Path) -> Vec<f32> {
        let mut m = Moving::new(from);
        let t0 = m.main.start;
        m.go(t0, to, p);
        (0..1500).map(|i| m.value(t0 + Duration::from_millis(i))).collect()
    }
    fn most(v: &[f32]) -> f32 {
        v.iter().copied().fold(f32::MIN, f32::max)
    }
    fn least(v: &[f32]) -> f32 {
        v.iter().copied().fold(f32::MAX, f32::min)
    }

    /// The drawing this was made after, read off every 67 ms.
    #[test]
    fn it_moves_like_the_drawing() {
        let m = Motion::default();
        let (o, c) = (m.open(212.0, 362.5), m.close((-212.0, 340.0), (-362.5, 62.0)));
        let drawn = [
            (340.0, 552.0, o.across, [461.4, 523.1, 554.6, 565.2, 564.5, 559.8]),
            (62.0, 424.5, o.down, [230.9, 360.0, 409.5, 432.2, 437.1, 434.0]),
            (552.0, 340.0, c.across, [501.0, 351.9, 326.1, 326.6, 336.2, 342.3]),
            (424.5, 62.0, c.down, [338.9, 122.4, 72.7, 51.6, 48.2, 52.2]),
        ];
        for (from, to, path, want) in drawn {
            let v = run(from, to, path);
            for (i, w) in want.iter().enumerate() {
                // Within 6 ms and 3% of the way: at its fastest it does 2% in a millisecond.
                let at = ((i + 1) as f32 * 200.0 / 3.0).round() as usize;
                let off = v[at - 6..=at + 6].iter().map(|is| (is - w).abs()).fold(f32::MAX, f32::min);
                assert!(off < 0.03 * (to - from).abs(), "{from} to {to}, step {i}: {}, not {w}", v[at]);
            }
            assert!((v[1499] - to).abs() < 0.1);
        }
        let heave = |p: Option<Push>, way: f32| {
            let mut x = Moving::new(0.0);
            let t0 = x.main.start;
            x.push(t0, p.unwrap(), way);
            let v: Vec<f32> = (0..1500).map(|i| x.value(t0 + Duration::from_millis(i))).collect();
            assert!(v[0].abs() < 0.01 && v[1499].abs() < 0.05);
            if way > 0.0 {
                most(&v)
            } else {
                least(&v)
            }
        };
        // Drawn: 10.7 and 4.8 for an island that is 62 high. Here it is 46, whatever comes out of it.
        for high in [362.5, 500.0, 800.0] {
            let (up, back) = (heave(m.open(212.0, high).heave, high), heave(m.close((-212.0, 340.0), (-high, 46.0)).heave, -high));
            assert!((up - 10.7 * 46.0 / 62.0).abs() < 0.4 && (back + 4.8 * 46.0 / 62.0).abs() < 0.4, "{high}: {up} {back}");
        }
    }
    /// Large panels do not wobble, and flat islands do not vanish.
    #[test]
    fn no_way_is_too_long() {
        let m = Motion::default();
        for way in [1.0, 40.0, 212.0, 600.0, 1500.0] {
            let p = m.open(way, way);
            for p in [p.across, p.down] {
                assert!(most(&run(0.0, way, p)) - way < 20.0, "{way}");
            }
            let end = 46.0;
            let p = m.close((-way, end), (-way, end));
            for p in [p.across, p.down] {
                let v = run(end + way, end, p);
                assert!(least(&v) > if way < 1000.0 { 32.0 } else { 20.0 } && most(&v) < end + way * 1.03, "{way}: {} {}", least(&v), most(&v));
            }
        }
    }
    /// A large panel is nearly there as soon as the drawn one is.
    #[test]
    fn large_is_not_heavy() {
        let m = Motion::default();
        let there = |way: f32, p: Path| run(0.0, way, p).iter().position(|x| x / way >= 0.9).unwrap() as f32;
        let drawn = (m.open(212.0, 362.0), m.close((-212.0, 340.0), (-362.0, 62.0)));
        for way in [450.0, 650.0, 900.0] {
            let (o, c) = (m.open(way, way), m.close((-way, 200.0), (-way, 46.0)));
            for (p, q) in [(o.across, drawn.0.across), (o.down, drawn.0.down), (c.down, drawn.1.down)] {
                let of = if q == drawn.0.across { 212.0 } else { 362.0 };
                let (is, was) = (there(way, p), there(of, q));
                assert!((is - was).abs() < 15.0, "{way}: {is} ms, drawn {was}");
            }
        }
    }
    /// Closing sets out gently and picks up speed evenly, however large the panel is.
    #[test]
    fn closing_picks_up_speed() {
        let m = Motion::default();
        for (wide, high) in [(212.0, 362.0), (300.0, 500.0), (440.0, 650.0), (600.0, 800.0)] {
            let p = m.close((-wide, 200.0), (-high, 46.0));
            for (way, p) in [(wide, p.across), (high, p.down)] {
                let v = run(0.0, 1.0, p);
                let speed: Vec<f32> = (0..36).map(|i| v[(i + 1) * 8] - v[i * 8]).collect();
                let top = (0..36).max_by(|a, b| speed[*a].total_cmp(&speed[*b])).unwrap();
                assert!((8..=12).contains(&top), "{way}: fastest at {} ms", top * 8);
                assert!(speed[0] < 0.006 && speed[1] < 0.012 && v[33] < 0.05, "{way}: {speed:?}");
                assert!(speed[..=top].windows(2).all(|s| s[1] > s[0] - 0.003), "{way}: {speed:?}");
                assert!(speed[top..].windows(2).all(|s| s[1] < s[0] + 0.003), "{way}: {speed:?}");
            }
        }
    }
    #[test]
    fn calm_does_not_swing() {
        let calm = Motion { style: Style::Calm, ..Default::default() };
        let (o, c) = (calm.open(212.0, 362.0), calm.close((-212.0, 340.0), (-362.0, 62.0)));
        assert!(o.heave.is_none() && c.heave.is_none());
        assert!(most(&run(62.0, 424.0, o.down)) <= 424.01 && least(&run(424.0, 62.0, c.down)) >= 61.99);
        let none = Motion { reduced: true, ..Default::default() };
        assert_eq!(none.open(212.0, 362.0), Pair::default());
        assert_eq!(none.close((-212.0, 340.0), (-362.0, 62.0)), Pair::default());
    }
    /// Closed and opened again at any moment: no jump in place or speed, and no wild swings.
    #[test]
    fn original_and_motion_endpoints() {
        let m = Motion::default();
        let p = m.open(410.0, 550.0);
        assert_eq!(p.blend(m.panel(), 0.0), Pair::from(m.panel()));
        assert_eq!(p.blend(m.panel(), 1.0), p);
        assert_ne!(p.blend(m.panel(), 0.5), p);
    }
    #[test]
    fn opening_can_be_interrupted() {
        let m = Motion::default();
        for (island, panel) in [(46.0, 424.0), (46.0, 900.0), (200.0, 560.0)] {
            for every in [30, 50, 80, 120, 200, 300] {
                let mut h = Moving::new(island);
                let mut now = h.main.start;
                for turn in 0..9 {
                    let (x, v) = h.at(now);
                    let to = if turn % 2 == 0 { panel } else { island };
                    let path = if turn % 2 == 0 { m.open(0.0, to - x).down } else { m.close((0.0, 1.0), (to - x, to)).down };
                    h.go(now, to, path);
                    let (x2, v2) = h.at(now);
                    assert!((x - x2).abs() < 1e-2 && (v - v2).abs() < 0.5, "{x} {x2} {v} {v2}");
                    for _ in 0..every {
                        now += Duration::from_millis(1);
                        let x = h.value(now);
                        assert!(x > island * 0.4 && x < panel * 1.12, "{island} to {panel} every {every}: {x}");
                    }
                }
                now += Duration::from_secs(2);
                assert!(h.settled(now) && (h.value(now) - panel).abs() < 0.01);
            }
        }
    }

    /// Things that slide side by side stay side by side, also when they turn round halfway.
    #[test]
    fn a_strip_does_not_come_apart() {
        let (m, t0) = (Motion::default(), Instant::now());
        let mut a = Animated::new(0.0);
        let mut b = a.shifted(300.0);
        let mut now = t0;
        for to in [-300.0, 0.0, -300.0, 0.0] {
            a.go(now, to, m.panel());
            b.go(now, to + 300.0, m.panel());
            for _ in 0..70 {
                now += Duration::from_millis(1);
                assert!((b.value(now) - a.value(now) - 300.0).abs() < 0.2);
            }
        }
    }
    #[test]
    fn the_bar_lifts_a_little_and_leaves_as_soon_as_before() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Default::default() };
            for (near, height) in [(0.0, 2.0..4.0), (1.0, 5.0..8.0)] {
                let at = |part| m.sink().unwrap().sample(0.0, -76.0 * m.run_up(near).unwrap(), 76.0, m.sinking().as_secs_f32() * part);
                assert!(height.contains(&-at(0.08).0), "{:?}", at(0.08));
                assert!(at(0.25).1 > 0.0, "on its way after a quarter of the time");
                assert!((0.9..=1.0).contains(&(at(1.0).0 / 76.0)));
            }
        }
        for m in [Motion { reduced: true, ..Default::default() }, Motion { style: Style::Calm, ..Default::default() }] {
            assert_eq!(m.run_up(1.0), None);
        }
    }
    #[test]
    fn it_is_there_when_it_says_so() {
        let t0 = Instant::now();
        for z in [0.5, 0.78, 1.0, 1.6] {
            let mut a = Animated::new(0.0);
            assert_eq!(a.left(t0, 1.0), Duration::ZERO);
            a.go(t0, 300.0, Some(Spring::new(21.0, z)));
            let there = a.left(t0, 1.0);
            assert!((a.value(t0 + there - Duration::from_millis(4)) - 300.0).abs() > 1.0, "{z}: not sooner");
            for ms in (0..1000).step_by(5) {
                assert!((a.value(t0 + there + Duration::from_millis(ms)) - 300.0).abs() <= 1.0, "{z}: and it stays");
            }
            let later = a.left(t0 + there / 2, 1.0);
            assert!(later.abs_diff(there / 2) <= Duration::from_millis(5), "{z}: {later:?} of {there:?}");
        }
    }
    #[test]
    fn velocity_is_the_derivative() {
        for z in [0.5, 0.8, 1.0, 1.6] {
            let s = Spring::new(12.0, z);
            let h = 1e-3;
            for t in [0.05f32, 0.2, 0.5] {
                let d = (s.sample(3.0, -4.0, 8.0, t + h).0 - s.sample(3.0, -4.0, 8.0, t - h).0) / (2.0 * h);
                assert!((d - s.sample(3.0, -4.0, 8.0, t).1).abs() < 0.05, "zeta {z} t {t}");
            }
        }
    }

    #[test]
    fn interrupting_does_not_jump() {
        let t0 = Instant::now();
        let mut a = Animated::new(0.0);
        a.go(t0, 100.0, Some(Spring::new(15.0, 0.75)));
        let mid = t0 + Duration::from_millis(90);
        let (x, v) = a.at(mid);
        a.go(mid, 20.0, Some(Spring::new(19.0, 1.0)));
        let (x2, v2) = a.at(mid);
        assert!((x - x2).abs() < 1e-3 && (v - v2).abs() < 1e-2 && v > 0.0);
    }

    #[test]
    fn reduced_motion_is_instant() {
        let m = Motion { reduced: true, ..Default::default() };
        assert!(m.panel().is_none() && m.content_in().is_zero());
        let mut a = Animated::new(0.0);
        a.go(Instant::now(), 5.0, m.panel());
        assert_eq!(a.value(Instant::now()), 5.0);
    }

    #[test]
    fn the_wave_starts_at_the_pointer() {
        let m = Motion::default();
        assert!(m.wave(0.0).is_zero() && m.wave(-5.0).is_zero());
        assert!(m.wave(100.0) < m.wave(300.0) && m.wave(1e6) <= Duration::from_millis(121));
        assert!(m.emerge(1.0).unwrap().overshoot() > m.emerge(0.0).unwrap().overshoot());
    }

    #[test]
    fn calm_never_overshoots() {
        let m = Motion { style: Style::Calm, ..Default::default() };
        assert_eq!(m.panel().unwrap().overshoot(), 0.0);
        assert_eq!(m.emerge(1.0).unwrap().overshoot(), 0.0);
        assert!(m.hop().is_zero());
    }
}
