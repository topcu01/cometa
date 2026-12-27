//! When to turn back, worked out from the way home and the charge.
//!
//! The Neo engine and the simulator ask the same code. It never flies: it says what to
//! do and the caller does it. Without fresh numbers there is no plan, and the fixed
//! battery limit rules alone, as it always did.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// What the pilot can set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    /// Turn back by itself. The button works either way.
    pub auto: bool,
    /// Charge left after landing at home, in percent.
    pub reserve_pct: f64,
    /// How much more than calculated the way home may cost.
    pub factor: f64,
    /// Farther than this it turns back.
    pub max_distance_m: f64,
}

impl Rules {
    pub const DEFAULT: Self = Self {
        auto: true,
        reserve_pct: 10.0,
        factor: 1.3,
        max_distance_m: 40.0,
    };
}

impl Default for Rules {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Fresh telemetry, all of the same moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub soc: f64,
    pub current_ma: f64,
    pub full_mah: f64,
    pub distance_m: f64,
    pub height_m: f64,
    /// Height it flies home at, if it is far enough to climb.
    pub return_height_m: f64,
    pub speed_ms: f64,
    /// A stick well pushed, or the cruise of a return: the speed says what the wind lets.
    pub cruising: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// Until it is on the ground at home.
    pub way_s: f64,
    /// Charge for that, with the factor.
    pub way_pct: f64,
    /// It turns back at this charge.
    pub turn_at_pct: f64,
    /// Flying time left until then, staying where it is.
    pub left_s: f64,
    /// From this far the charge of now would still bring it home.
    pub reach_m: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    Battery,
    Distance,
    Link,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    Fly,
    /// Soon.
    Warn(Reason),
    /// It turns back in so many seconds, unless the pilot says no.
    Countdown(f64),
    Home(Reason),
    /// Here and now.
    Land,
}

/// What the caller knows about the flight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Situation {
    pub flying: bool,
    /// The drone itself says that it is on its way home.
    pub homing: bool,
    /// Asked to, and its answer is still awaited.
    pub asked: bool,
    /// Home point, position and no Safe mode.
    pub can_home: bool,
    pub weak_link: bool,
    pub soc: Option<f64>,
    /// The fixed limit: it lands on the spot.
    pub land_soc: f64,
}

/// A Neo hovers for some 18 minutes at best.
const HOVER_PCT_S: f64 = 100.0 / (17.0 * 60.0);
/// Below it nothing is worth trying.
const EMPTY_PCT: f64 = 3.0;
/// Speed home in calm air, and what is assumed until the flight has shown one.
const CRUISE_MS: f64 = 5.0;
const UNKNOWN_MS: f64 = 3.0;
const SLOWEST_MS: f64 = 0.5;
const TURN_S: f64 = 8.0;
const CLIMB_MS: f64 = 2.0;
const SINK_MS: f64 = 1.0;
const TOUCHDOWN_S: f64 = 5.0;
/// DJI: farther than 20 m it climbs to the return height first. Counted a little before.
const CLIMBS_FROM_M: f64 = 15.0;
const CURRENT_TAU_S: f64 = 20.0;
const STEADY_S: f64 = 3.0;
pub const COUNTDOWN_S: f64 = 10.0;
const WARN_PCT: f64 = 5.0;
const WEAK_S: f64 = 3.0;
/// Closer than this the pilot can walk to it.
const NEAR_M: f64 = 10.0;

#[derive(Debug, Clone, Default)]
pub struct Homeward {
    clock: f64,
    current_ma: Option<f64>,
    /// When the charge went down a point: (time, charge).
    drops: VecDeque<(f64, f64)>,
    steady_s: f64,
    steady_sum: f64,
    slowest_ms: Option<f64>,
    countdown: Option<f64>,
    weak_s: f64,
    /// The pilot said no at this charge.
    declined_soc: Option<f64>,
    declined_far: bool,
    declined_weak: bool,
}

impl Homeward {
    /// Every tick in the air, with what is fresh.
    pub fn observe(&mut self, dt: f64, r: Option<&Reading>) {
        self.clock += dt;
        let Some(r) = r else {
            self.steady_s = 0.0;
            self.steady_sum = 0.0;
            return;
        };
        if r.current_ma.abs() > 0.0 {
            let now = r.current_ma.abs();
            let mean = self.current_ma.get_or_insert(now);
            *mean += (now - *mean) * (dt / CURRENT_TAU_S).min(1.0);
        }
        let point = r.soc.floor();
        if self.drops.back().is_none_or(|&(_, last)| point < last) {
            self.drops.push_back((self.clock, point));
            if self.drops.len() > 7 {
                self.drops.pop_front();
            }
        }
        if r.cruising && r.distance_m > NEAR_M {
            self.steady_s += dt;
            self.steady_sum += r.speed_ms * dt;
            if self.steady_s >= STEADY_S {
                let mean = self.steady_sum / self.steady_s;
                self.slowest_ms = Some(self.slowest_ms.map_or(mean, |s| s.min(mean)));
                self.steady_s = 0.0;
                self.steady_sum = 0.0;
            }
        } else {
            self.steady_s = 0.0;
            self.steady_sum = 0.0;
        }
    }

    /// Percent per second: the worst of what the current says, what the charge really
    /// loses (an old battery loses more than its label says) and a plain hover.
    fn rate(&self, r: &Reading) -> f64 {
        let by_current = match self.current_ma {
            Some(ma) if r.full_mah > 0.0 => ma * 100.0 / (3600.0 * r.full_mah),
            _ => 0.0,
        };
        // The first point was already begun when it was seen.
        let mut drops = self.drops.iter().skip(1);
        let by_charge = match (drops.next(), self.drops.back()) {
            (Some(&(t0, a)), Some(&(t1, b))) if a - b >= 2.0 && t1 > t0 => (a - b) / (t1 - t0),
            _ => 0.0,
        };
        HOVER_PCT_S.max(by_current).max(by_charge)
    }

    pub fn plan(&self, r: &Reading, rules: &Rules) -> Option<Plan> {
        let numbers = [
            r.soc,
            r.distance_m,
            r.height_m,
            r.return_height_m,
            r.speed_ms,
        ];
        if numbers.iter().any(|n| !n.is_finite()) {
            return None;
        }
        let height = r.height_m.max(0.0);
        let speed = self
            .slowest_ms
            .unwrap_or(UNKNOWN_MS)
            .clamp(SLOWEST_MS, CRUISE_MS);
        // Everything but the distance itself.
        let fixed_s = |far: bool| {
            let top = if far {
                height.max(r.return_height_m)
            } else {
                height
            };
            TURN_S + (top - height) / CLIMB_MS + top / SINK_MS + TOUCHDOWN_S
        };
        let way_s = fixed_s(r.distance_m > CLIMBS_FROM_M) + r.distance_m / speed;
        let rate = self.rate(r);
        let way_pct = way_s * rate * rules.factor.max(1.0);
        let turn_at_pct = way_pct + COUNTDOWN_S * rate + rules.reserve_pct.max(0.0);
        // The same sum, solved for the distance.
        let way_left_s =
            ((r.soc - rules.reserve_pct.max(0.0)) / rate - COUNTDOWN_S) / rules.factor.max(1.0);
        let reach = |far| (way_left_s - fixed_s(far)) * speed;
        let reach_m = if reach(true) > CLIMBS_FROM_M {
            reach(true)
        } else {
            reach(false).clamp(0.0, CLIMBS_FROM_M)
        };
        Some(Plan {
            reach_m,
            way_s,
            way_pct,
            turn_at_pct,
            left_s: ((r.soc - turn_at_pct) / rate).max(0.0),
        })
    }

    /// The charge is enough for the way, the reserve not counted.
    pub fn carries(&self, soc: Option<f64>, r: Option<&Reading>, rules: &Rules) -> bool {
        let plan = r.and_then(|r| self.plan(r, rules));
        matches!((soc, plan), (Some(soc), Some(p)) if soc >= p.way_pct + EMPTY_PCT)
    }

    /// The pilot takes over, or the drone gave up: not again for the same reason until things change.
    pub fn decline(&mut self, soc: Option<f64>) {
        self.countdown = None;
        self.declined_soc = soc;
        self.declined_far = true;
        self.declined_weak = true;
    }

    pub fn landed(&mut self) {
        *self = Self::default();
    }

    pub fn countdown(&self) -> Option<f64> {
        self.countdown
    }

    pub fn decide(&mut self, dt: f64, s: &Situation, r: Option<&Reading>, rules: &Rules) -> Order {
        if !s.flying {
            self.countdown = None;
            return Order::Fly;
        }
        let plan = r.and_then(|r| self.plan(r, rules));
        let carries = self.carries(s.soc, r, rules);
        if s.soc.is_some_and(|soc| soc <= s.land_soc) && !((s.homing || s.asked) && carries) {
            self.countdown = None;
            return Order::Land;
        }
        self.weak_s = if s.weak_link { self.weak_s + dt } else { 0.0 };
        let (Some(r), Some(plan), Some(soc)) = (r, plan, s.soc) else {
            self.countdown = None;
            return Order::Fly;
        };
        if self.declined_soc.is_some_and(|at| soc <= at - 4.0) {
            self.declined_soc = None;
        }
        if r.distance_m < rules.max_distance_m * 0.8 {
            self.declined_far = false;
        }
        if !s.weak_link {
            self.declined_weak = false;
        }
        if s.homing || !s.can_home || !rules.auto {
            self.countdown = None;
            return Order::Fly;
        }
        if self.weak_s >= WEAK_S && r.distance_m > NEAR_M && !self.declined_weak {
            return Order::Home(Reason::Link);
        }
        if r.distance_m > rules.max_distance_m && !self.declined_far {
            return Order::Home(Reason::Distance);
        }
        if self.declined_soc.is_none() && carries && soc <= plan.turn_at_pct {
            let left = self.countdown.unwrap_or(COUNTDOWN_S) - dt;
            if left > 0.0 {
                self.countdown = Some(left);
                return Order::Countdown(left);
            }
            self.countdown = None;
            return Order::Home(Reason::Battery);
        }
        self.countdown = None;
        if self.declined_soc.is_none() && soc <= plan.turn_at_pct + WARN_PCT {
            return Order::Warn(Reason::Battery);
        }
        if r.distance_m > rules.max_distance_m * 0.8 && !self.declined_far {
            return Order::Warn(Reason::Distance);
        }
        Order::Fly
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(distance_m: f64, height_m: f64, soc: f64) -> Reading {
        Reading {
            soc,
            current_ma: 4800.0,
            full_mah: 1435.0,
            distance_m,
            height_m,
            return_height_m: 30.0,
            speed_ms: 0.0,
            cruising: false,
        }
    }

    fn air(soc: f64) -> Situation {
        Situation {
            flying: true,
            homing: false,
            asked: false,
            can_home: true,
            weak_link: false,
            soc: Some(soc),
            land_soc: 12.0,
        }
    }

    #[test]
    fn from_its_reach_it_would_turn_back_now() {
        let h = Homeward::default();
        for soc in [12.0, 14.0, 20.0, 35.0, 80.0] {
            let reach = h.plan(&at(5.0, 2.0, soc), &Rules::DEFAULT).unwrap().reach_m;
            if reach > 0.0 {
                let there = h.plan(&at(reach, 2.0, soc), &Rules::DEFAULT).unwrap();
                assert!(there.turn_at_pct <= soc + 1e-6, "{soc}: {reach}");
            }
            let beyond = h.plan(&at(reach + 1.0, 2.0, soc), &Rules::DEFAULT).unwrap();
            assert!(beyond.turn_at_pct > soc, "{soc}: {reach}");
        }
    }

    #[test]
    fn farther_and_against_the_wind_it_turns_back_earlier() {
        let mut calm = Homeward::default();
        let turn = |h: &Homeward, d| h.plan(&at(d, 5.0, 50.0), &Rules::DEFAULT).unwrap();
        assert!(turn(&calm, 45.0).turn_at_pct > turn(&calm, 8.0).turn_at_pct + 3.0);
        // Never later than the fixed limit, even over the take-off point.
        assert!(turn(&calm, 0.0).turn_at_pct > 12.0);
        let before = turn(&calm, 45.0).turn_at_pct;
        for _ in 0..40 {
            let slow = Reading {
                speed_ms: 0.8,
                cruising: true,
                ..at(45.0, 5.0, 50.0)
            };
            calm.observe(0.1, Some(&slow));
        }
        assert!(turn(&calm, 45.0).turn_at_pct > before + 3.0);
    }

    #[test]
    fn an_old_battery_counts_by_what_it_really_loses() {
        let mut h = Homeward::default();
        let fresh = h.plan(&at(30.0, 5.0, 50.0), &Rules::DEFAULT).unwrap();
        for i in 0..600 {
            // A point every 5 s, twice what the current says.
            let soc = 60.0 - f64::from(i) / 50.0;
            h.observe(0.1, Some(&at(30.0, 5.0, soc)));
        }
        let old = h.plan(&at(30.0, 5.0, 48.0), &Rules::DEFAULT).unwrap();
        assert!(old.way_pct > fresh.way_pct * 1.5, "{old:?} {fresh:?}");
    }

    #[test]
    fn the_fixed_limit_never_cuts_a_return_that_the_charge_carries() {
        let mut h = Homeward::default();
        let r = at(8.0, 2.0, 12.0);
        let homing = Situation {
            homing: true,
            asked: false,
            ..air(12.0)
        };
        let rules = Rules::DEFAULT;
        assert_eq!(h.decide(0.1, &homing, Some(&r), &rules), Order::Fly);
        // Outside a return, without numbers, or when it does not carry: as always.
        assert_eq!(h.decide(0.1, &air(12.0), Some(&r), &rules), Order::Land);
        assert_eq!(h.decide(0.1, &homing, None, &rules), Order::Land);
        let far = at(120.0, 2.0, 9.0);
        let low = Situation {
            soc: Some(9.0),
            ..homing
        };
        assert_eq!(h.decide(0.1, &low, Some(&far), &rules), Order::Land);
    }

    #[test]
    fn low_charge_warns_counts_down_and_goes_home_unless_the_pilot_says_no() {
        let mut h = Homeward::default();
        let rules = Rules::DEFAULT;
        let turn = h
            .plan(&at(18.0, 3.0, 50.0), &rules)
            .unwrap()
            .turn_at_pct
            .floor();
        let ask = |h: &mut Homeward, soc: f64| {
            h.decide(0.5, &air(soc), Some(&at(18.0, 3.0, soc)), &rules)
        };
        assert_eq!(ask(&mut h, turn + 20.0), Order::Fly);
        assert_eq!(ask(&mut h, turn + 3.0), Order::Warn(Reason::Battery));
        assert!(matches!(ask(&mut h, turn), Order::Countdown(_)));
        let mut last = Order::Fly;
        for _ in 0..19 {
            last = ask(&mut h, turn);
        }
        assert_eq!(last, Order::Home(Reason::Battery));
        h.decline(Some(turn));
        assert_eq!(ask(&mut h, turn - 0.5), Order::Fly);
    }

    #[test]
    fn too_far_or_a_weak_link_brings_it_home_once() {
        let mut h = Homeward::default();
        let rules = Rules::DEFAULT;
        let far = at(41.0, 3.0, 80.0);
        assert_eq!(
            h.decide(0.1, &air(80.0), Some(&at(35.0, 3.0, 80.0)), &rules),
            Order::Warn(Reason::Distance)
        );
        assert_eq!(
            h.decide(0.1, &air(80.0), Some(&far), &rules),
            Order::Home(Reason::Distance)
        );
        h.decline(Some(80.0));
        assert_eq!(h.decide(0.1, &air(80.0), Some(&far), &rules), Order::Fly);
        let weak = Situation {
            weak_link: true,
            ..air(80.0)
        };
        let mut h = Homeward::default();
        let near = at(20.0, 3.0, 80.0);
        assert_eq!(h.decide(2.0, &weak, Some(&near), &rules), Order::Fly);
        assert_eq!(
            h.decide(2.0, &weak, Some(&near), &rules),
            Order::Home(Reason::Link)
        );
        // Safe mode or no home point: never.
        let cannot = Situation {
            can_home: false,
            ..weak
        };
        assert_eq!(h.decide(9.0, &cannot, Some(&far), &rules), Order::Fly);
    }
}
