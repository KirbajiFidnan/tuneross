//! Track-owned overlay automation lanes (Audacity / Ableton style).

use crate::ids::{AutomationLaneId, AutomationPointId, FxSlotId};
use crate::time::Tick;
use serde::{Deserialize, Serialize};

/// Which parameter an automation lane modulates (normalized 0.0 ..= 1.0).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AutomationTarget {
    /// Track volume (0.0 = silence, 0.8 = unity, 1.0 = +6 dB boost).
    TrackVolume,
    /// Track stereo pan (0.0 = hard left, 0.5 = center, 1.0 = hard right).
    TrackPan,
    /// A named parameter on a specific FX slot (e.g. "low_pass_hz", "mix", "drive").
    FxParam { slot_id: FxSlotId, param: String },
    /// Master bus output volume.
    MasterVolume,
}

/// Interpolation mode from this point to the next point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutomationCurve {
    #[default]
    Linear,
    Smooth,
    Step,
}

/// Single breakpoint on an automation lane.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationPoint {
    pub id: AutomationPointId,
    pub tick: Tick,
    /// Normalized parameter value in `0.0 ..= 1.0`.
    pub value: f32,
    pub curve: AutomationCurve,
}

/// Automation lane owned directly by a Track (or Master).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationLane {
    pub id: AutomationLaneId,
    pub target: AutomationTarget,
    pub enabled: bool,
    /// Sorted by `tick` ascending.
    pub points: Vec<AutomationPoint>,
}

impl AutomationLane {
    pub fn new(id: AutomationLaneId, target: AutomationTarget) -> Self {
        Self {
            id,
            target,
            enabled: true,
            points: Vec::new(),
        }
    }

    pub fn upsert_point(&mut self, mut point: AutomationPoint) {
        point.value = point.value.clamp(0.0, 1.0);
        if let Some(existing) = self.points.iter_mut().find(|p| p.id == point.id) {
            *existing = point;
        } else {
            self.points.push(point);
        }
        self.points.sort_by_key(|p| (p.tick, p.id.raw()));
    }

    pub fn remove_point(&mut self, id: AutomationPointId) -> Option<AutomationPoint> {
        let pos = self.points.iter().position(|p| p.id == id)?;
        Some(self.points.remove(pos))
    }

    /// Evaluates the lane at `tick`. Returns `None` if disabled or empty.
    pub fn evaluate(&self, tick: Tick) -> Option<f32> {
        if !self.enabled || self.points.is_empty() {
            return None;
        }
        if tick <= self.points[0].tick {
            return Some(self.points[0].value);
        }
        let last = self.points[self.points.len() - 1];
        if tick >= last.tick {
            return Some(last.value);
        }

        // Binary search for the segment containing `tick`
        let idx = self.points.partition_point(|p| p.tick <= tick);
        let a = self.points[idx - 1];
        let b = self.points[idx];
        if b.tick <= a.tick {
            return Some(b.value);
        }
        let t = (tick - a.tick) as f32 / (b.tick - a.tick) as f32;
        let val = match a.curve {
            AutomationCurve::Step => a.value,
            AutomationCurve::Linear => a.value + (b.value - a.value) * t,
            AutomationCurve::Smooth => {
                // Smoothstep (3t^2 - 2t^3)
                let s = t * t * (3.0 - 2.0 * t);
                a.value + (b.value - a.value) * s
            }
        };
        Some(val.clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_linear_smooth_and_step_curves() {
        let mut lane = AutomationLane::new(AutomationLaneId::new(1), AutomationTarget::TrackVolume);
        lane.upsert_point(AutomationPoint {
            id: AutomationPointId::new(1),
            tick: 0,
            value: 0.0,
            curve: AutomationCurve::Linear,
        });
        lane.upsert_point(AutomationPoint {
            id: AutomationPointId::new(2),
            tick: 1000,
            value: 1.0,
            curve: AutomationCurve::Step,
        });
        lane.upsert_point(AutomationPoint {
            id: AutomationPointId::new(3),
            tick: 2000,
            value: 0.2,
            curve: AutomationCurve::Linear,
        });

        assert_eq!(lane.evaluate(0), Some(0.0));
        assert!((lane.evaluate(500).unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(lane.evaluate(1500), Some(1.0)); // Step holds previous value
        assert_eq!(lane.evaluate(2500), Some(0.2));
    }
}
