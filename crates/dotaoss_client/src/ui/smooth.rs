//! Motion between snapshots: where things are drawn on frames that fall
//! between two ticks.
//!
//! Every unit and missile is drawn on the line from where the snapshot
//! before the latest put it to where the latest puts it, so what is shown
//! trails the server by at most one tick and never jumps.

use dotaoss_proto::{EntityId, ProjectileView, UnitView, WorldView};

pub use crate::interp::radians;
use crate::interp::{between, units_at};

/// Seconds between snapshots assumed before any have been timed.
const FIRST_INTERVAL: f32 = 1.0 / 30.0;

/// The clock between snapshots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Smooth {
    /// Seconds since the latest snapshot came in.
    pub since: f32,
    /// Seconds between snapshots, a running average.
    pub interval: f32,
}

impl Smooth {
    /// Notes that a snapshot came in.
    ///
    /// Snapshots that come in together, as after a stall or in a fast
    /// replay, leave the average alone.
    pub fn snapshot(&mut self) {
        if self.since > 0.002 {
            let seen = self.since.clamp(1.0 / 480.0, 0.25);
            self.interval += (seen - self.interval) * 0.2;
        }
        self.since = 0.0;
    }

    /// Moves the clock on by one frame.
    pub fn advance(&mut self, dt: f32) {
        self.since = (self.since + dt.max(0.0)).min(10.0);
    }

    /// How far between the two latest snapshots the frame is, 0 to 1.
    pub fn alpha(&self) -> f32 {
        (self.since / self.interval.max(1e-3)).clamp(0.0, 1.0)
    }
}

impl Default for Smooth {
    /// A clock that has timed nothing yet.
    fn default() -> Smooth {
        Smooth {
            since: 0.0,
            interval: FIRST_INTERVAL,
        }
    }
}

/// A unit as drawn this frame.
#[derive(Clone, Copy, Debug)]
pub struct Body<'a> {
    pub unit: &'a UnitView,
    pub x: f32,
    pub y: f32,
    /// Drawn facing, radians counter-clockwise from the world X axis.
    pub facing: f32,
    /// Forced elevation above the ordinary model, interpolated with the body.
    pub height: f32,
}

/// A missile as drawn this frame, and where it was a tick ago.
#[derive(Clone, Copy, Debug)]
pub struct Flight {
    pub missile: ProjectileView,
    pub x: f32,
    pub y: f32,
    /// World X one tick back along its path; its own X when just launched.
    pub tail_x: f32,
    /// World Y one tick back along its path.
    pub tail_y: f32,
}

/// Every unit of `view` as drawn `k` of the way from `prev`, in the order of
/// the view: sorted by id.
pub fn bodies<'a>(view: &'a WorldView, prev: Option<&WorldView>, k: f32) -> Vec<Body<'a>> {
    units_at(prev, view, k)
        .filter(|drawn| drawn.unit.has_world_body())
        .map(|drawn| Body {
            unit: drawn.unit,
            x: drawn.pos[0],
            y: drawn.pos[1],
            facing: drawn.facing,
            height: drawn.height,
        })
        .collect()
}

/// The body of one unit among `bodies`, which are sorted by id.
pub fn body_of<'b, 'a>(bodies: &'b [Body<'a>], id: EntityId) -> Option<&'b Body<'a>> {
    bodies
        .binary_search_by_key(&id, |body| body.unit.id)
        .ok()
        .map(|at| &bodies[at])
}

/// Draws a projectile between consecutive observations.
pub fn interpolate_flight(
    missile: &ProjectileView,
    previous: Option<&ProjectileView>,
    fraction: f32,
) -> Flight {
    let to = [missile.pos.x.to_f32(), missile.pos.y.to_f32()];
    let from = previous.map_or(to, |old| [old.pos.x.to_f32(), old.pos.y.to_f32()]);
    let ([x, y], _) = between(from, to, fraction);
    Flight {
        missile: *missile,
        x,
        y,
        tail_x: x - (to[0] - from[0]),
        tail_y: y - (to[1] - from[1]),
    }
}

/// Every missile of `view` as drawn `k` of the way from `prev`.
pub fn flights(view: &WorldView, prev: Option<&WorldView>, k: f32) -> Vec<Flight> {
    view.projectiles
        .iter()
        .map(|missile| {
            interpolate_flight(missile, prev.and_then(|old| old.projectile(missile.id)), k)
        })
        .collect()
}
