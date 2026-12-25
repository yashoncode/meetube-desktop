//! Some backends send continuous point gestures without native inertia.
//! Leave line deltas (including fractional ones) to MeeTube's wheel spring.

use egui::{
    Event, Modifiers, MouseWheelSource as Source, MouseWheelUnit as Unit, RawInput,
    TouchPhase as Phase, Vec2,
};

#[derive(Default)]
pub(super) struct Touchpad {
    last: f64,
    speed: Vec2,
    modifiers: Modifiers,
    touching: bool,
}

impl Touchpad {
    /// None leaves the frame to the original wheel handler. Only an explicit
    /// gesture can start a fling. Never infer a release from a gap in input.
    pub(super) fn step(&mut self, input: &mut RawInput, now: f64) -> Option<bool> {
        // A wheel, zoom or native momentum takes priority, even in a mixed batch.
        if input.events.iter().any(|event| matches!(event, Event::MouseWheel { unit, source, modifiers, .. }
            if *unit != Unit::Point || *source != Source::Unknown || modifiers.ctrl || modifiers.command)) {
            *self = Self::default();
            return None;
        }
        let mut movement = Vec2::ZERO;
        let mut sample = Vec2::ZERO;
        let mut handled = false;
        input.events.retain(|e| {
            let Event::MouseWheel {
                phase,
                modifiers,
                delta,
                ..
            } = *e
            else {
                return true;
            };
            if !self.touching && phase != Phase::Start {
                *self = Self::default();
                return true;
            }
            handled = true;
            if phase == Phase::Cancel {
                sample = Vec2::ZERO;
                *self = Self::default();
                return false;
            }
            if phase == Phase::Start || modifiers != self.modifiers {
                *self = Self {
                    last: now,
                    touching: true,
                    modifiers,
                    ..Default::default()
                };
                sample = Vec2::ZERO;
            }
            // egui applies only Move and clears the whole frame on End. Keep
            // movement delivered with either boundary, already in logical points.
            movement += delta;
            if sample.dot(delta) < 0.0 {
                sample = Vec2::ZERO;
            }
            sample += delta;
            self.touching = phase != Phase::End;
            false
        });

        let dt = (now - self.last) as f32;
        let source = if handled {
            // All events in the batch have the same timestamp.
            if dt > 0.05 || self.speed.dot(sample) < 0.0 {
                self.speed = Vec2::ZERO;
            }
            if sample != Vec2::ZERO {
                if (0.001..=0.05).contains(&dt) {
                    let weight = if self.speed == Vec2::ZERO {
                        1.0
                    } else {
                        1.0 - (-dt / 0.035).exp()
                    };
                    self.speed += (sample / dt - self.speed) * weight;
                }
                self.last = now;
            }
            if !self.touching {
                self.last = now;
                let speed = self.speed.length();
                if speed < 80.0 {
                    self.speed = Vec2::ZERO;
                } else if speed > 4000.0 {
                    self.speed *= 4000.0 / speed;
                }
            }
            Source::Unknown
        } else {
            if self.touching || self.speed == Vec2::ZERO {
                return None;
            }
            if !(0.0..=0.25).contains(&dt) {
                *self = Self::default();
                return None;
            }
            // Integrate exponential deceleration over the real frame interval.
            self.last = now;
            let fade = (-10.0 * dt).exp();
            movement = self.speed * ((1.0 - fade) / 10.0);
            self.speed *= fade;
            if self.speed.length() < 5.0 {
                self.speed = Vec2::ZERO;
            }
            Source::Momentum
        };
        if movement != Vec2::ZERO {
            // Keep every move under egui's 8 point resmoothing threshold, even
            // when Shift folds both axes together. Bound work for large inputs.
            let n = ((movement.x.abs() + movement.y.abs()) / 7.0)
                .ceil()
                .clamp(1.0, 128.0);
            let part = Event::MouseWheel {
                unit: Unit::Point,
                delta: movement / n,
                phase: Phase::Move,
                source,
                modifiers: self.modifiers,
            };
            input.events.extend(std::iter::repeat_n(part, n as usize));
        }
        Some(!self.touching && self.speed != Vec2::ZERO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::extras::Glide;

    fn point(phase: Phase, delta: Vec2) -> Event {
        Event::MouseWheel {
            unit: Unit::Point,
            phase,
            delta,
            source: Source::Unknown,
            modifiers: Modifiers::NONE,
        }
    }

    fn frame(glide: &mut Glide, time: f64, events: Vec<Event>) -> (Vec2, bool) {
        let mut input = RawInput {
            time: Some(time),
            events,
            ..Default::default()
        };
        let more = glide.step(&mut input);
        let mut movement = Vec2::ZERO;
        for event in input.events {
            if let Event::MouseWheel { delta, .. } = event {
                movement += delta;
            }
        }
        (movement, more)
    }

    #[test]
    fn batched_gesture_keeps_every_point_in_the_same_frame() {
        let ctx = egui::Context::default();
        let mut glide = Glide::default();
        let small = Vec2::new(-0.125, 0.25);
        let large = Vec2::new(5.5, 36.75);
        let gesture = vec![
            point(Phase::Start, small),
            point(Phase::Move, large),
            point(Phase::End, small),
        ];
        for (events, expected) in [(gesture, large + small * 2.0), (vec![], Vec2::ZERO)] {
            let mut input = RawInput {
                events,
                ..Default::default()
            };
            assert!(!glide.step(&mut input));
            ctx.run_ui(input, |ui| {
                let delta = ui.input(|i| i.smooth_scroll_delta());
                assert!((delta - expected).length() < 0.001);
            })
            .textures_delta
            .clear();
        }
    }

    #[test]
    fn flick_distance_is_independent_of_refresh_rate() {
        for hz in [30, 60, 90, 120, 144, 240] {
            let mut g = Glide::default();
            let dt = 1.0 / hz as f64;
            let step = Vec2::new(0.0, -600.0 * dt as f32);
            frame(&mut g, 0.0, vec![point(Phase::Start, Vec2::ZERO)]);
            for i in 1..=4 {
                let (way, more) = frame(&mut g, i as f64 * dt, vec![point(Phase::Move, step)]);
                assert!((way - step).length() < 0.001 && !more);
            }
            assert!(frame(&mut g, 5.0 * dt, vec![point(Phase::End, Vec2::ZERO)]).1);
            let mut distance = 0.0;
            let mut previous = -step.y;
            for i in 6..=hz + 6 {
                let (way, more) = frame(&mut g, i as f64 * dt, vec![]);
                assert!(way.y <= 0.0 && -way.y <= previous);
                previous = -way.y;
                distance -= way.y;
                if !more {
                    break;
                }
            }
            assert!((59.4..60.1).contains(&distance), "{hz} Hz: {distance}");
            assert_eq!(frame(&mut g, 2.0, vec![]), (Vec2::ZERO, false));
        }
    }

    #[test]
    fn reversal_rest_and_cancellation_stop_the_previous_motion() {
        let mut g = Glide::default();
        let d = Vec2::Y * 5.0;
        frame(&mut g, 0.0, vec![point(Phase::Start, d)]);
        frame(&mut g, 0.01, vec![point(Phase::Move, d)]);
        assert_eq!(
            frame(&mut g, 0.02, vec![point(Phase::Move, -d)]),
            (-d, false)
        );
        assert!(frame(&mut g, 0.03, vec![point(Phase::End, Vec2::ZERO)]).1);
        assert!(frame(&mut g, 0.04, vec![]).0.y < 0.0);
        assert_eq!(
            frame(&mut g, 0.05, vec![point(Phase::Start, d)]),
            (d, false)
        );
        frame(&mut g, 0.06, vec![point(Phase::Move, d)]);
        assert!(!frame(&mut g, 0.07, vec![point(Phase::Cancel, Vec2::ZERO)]).1);
        frame(&mut g, 0.10, vec![point(Phase::Start, d)]);
        frame(&mut g, 0.11, vec![point(Phase::Move, d)]);
        assert!(!frame(&mut g, 0.25, vec![point(Phase::End, Vec2::ZERO)]).1);
    }

    #[test]
    fn wheel_zoom_and_native_momentum_are_untouched() {
        for (source, modifiers) in [
            (Source::Wheel, Modifiers::NONE),
            (Source::Unknown, Modifiers::CTRL),
            (Source::Trackpad, Modifiers::NONE),
            (Source::Momentum, Modifiers::NONE),
        ] {
            let mut g = Glide::default();
            let d = Vec2::Y * 10.0;
            frame(&mut g, 0.0, vec![point(Phase::Start, d)]);
            frame(&mut g, 0.01, vec![point(Phase::Move, d)]);
            frame(&mut g, 0.02, vec![point(Phase::End, Vec2::ZERO)]);
            let native = Event::MouseWheel {
                unit: Unit::Point,
                delta: -d,
                phase: Phase::Move,
                source,
                modifiers,
            };
            let mut input = RawInput {
                time: Some(0.03),
                events: vec![native.clone()],
                ..Default::default()
            };
            assert!(!g.step(&mut input));
            assert_eq!(input.events, [native]);
        }
    }
}
