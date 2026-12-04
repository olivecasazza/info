use std::sync::Arc;

use crate::utils::clamp_magnitude;
use kd_tree::KdPoint;
use nalgebra::Vector2;

use super::bird_config::BirdConfig;

/// Most neighbors a bird steers by, itself included.
pub const NEIGHBOR_CAP: usize = 30;

#[derive(Clone)]
pub struct Bird {
    pub position: Vector2<f32>,
    pub velocity: Vector2<f32>,
    pub acceleration: Vector2<f32>,
    /// Shared, so the per-frame copy of every bird is a refcount bump rather
    /// than a String allocation.
    pub config_id: Arc<str>,
}

impl KdPoint for Bird {
    type Scalar = f32;
    type Dim = typenum::U2;
    fn at(&self, k: usize) -> f32 {
        self.position[k]
    }
}

/// The first `k` birds within `radius` of `query`, with their squared
/// distances, into `out` (cleared first). The query bird itself counts.
///
/// `items` is a kd-tree's item slice in its build layout (median at `len/2`,
/// axes alternating from x). The walk is `kd_tree`'s own `within_radius`
/// order (node, then lower, then upper subtree, pruned by the query's
/// bounding box), so the birds found are exactly the first `k` that
/// `within_radius(..)[..k]` returns. The difference is cost: this stops at
/// `k`, where collecting every bird in the radius and truncating afterwards
/// cost O(clump size) per bird inside a dense clump.
pub fn first_within<'a>(
    items: &'a [Bird],
    query: &Vector2<f32>,
    radius: f32,
    k: usize,
    out: &mut Vec<(f32, &'a Bird)>,
) {
    /// Returns true once `out` holds `k` birds.
    fn recurse<'a>(
        items: &'a [Bird],
        query: &Vector2<f32>,
        axis: usize,
        radius: f32,
        k: usize,
        out: &mut Vec<(f32, &'a Bird)>,
    ) -> bool {
        let mid = items.len() / 2;
        let (lower, item, upper) = (&items[..mid], &items[mid], &items[mid + 1..]);
        let coord = item.position[axis];
        if coord < query[axis] - radius {
            return !upper.is_empty() && recurse(upper, query, axis ^ 1, radius, k, out);
        }
        if coord > query[axis] + radius {
            return !lower.is_empty() && recurse(lower, query, axis ^ 1, radius, k, out);
        }
        let d2 = (item.position - query).norm_squared();
        if d2 < radius * radius {
            out.push((d2, item));
            if out.len() == k {
                return true;
            }
        }
        (!lower.is_empty() && recurse(lower, query, axis ^ 1, radius, k, out))
            || (!upper.is_empty() && recurse(upper, query, axis ^ 1, radius, k, out))
    }
    out.clear();
    if k > 0 && !items.is_empty() {
        recurse(items, query, 0, radius, k, out);
    }
}

impl Bird {
    /// Update bird forces and physics in a single pass over at most
    /// [`NEIGHBOR_CAP`] neighbors.
    ///
    /// `frames` is how many 60 Hz frames this step stands for: motion is
    /// integrated per second, not per rendered frame, so the flock moves at
    /// the same speed at 30, 60 or 144 fps and a dropped frame does not slow
    /// it down. `scratch` is reused across birds to avoid an allocation each.
    #[allow(clippy::too_many_arguments)]
    pub fn update_bird<'a>(
        &mut self,
        birds: &'a [Bird],
        bird_config: &BirdConfig,
        width: &f32,
        height: &f32,
        time_step: &f32,
        frames: f32,
        scratch: &mut Vec<(f32, &'a Bird)>,
    ) {
        // Reset acceleration each frame
        self.acceleration = Vector2::new(0.0, 0.0);

        first_within(
            birds,
            &self.position,
            bird_config.neighbor_distance,
            NEIGHBOR_CAP,
            scratch,
        );
        let neighbors = &scratch[..];

        if !neighbors.is_empty() {
            let mut sep_steer = Vector2::new(0.0, 0.0);
            let mut ali_sum = Vector2::new(0.0, 0.0);
            let mut coh_sum = Vector2::new(0.0, 0.0);
            let mut sep_count = 0usize;
            let n = neighbors.len();

            for &(d2, other) in neighbors {
                let d = d2.sqrt();

                // Alignment: average velocity of all neighbors
                ali_sum += other.velocity;
                // Cohesion: negative sum of positions (matches original behavior)
                coh_sum -= other.position;

                // Separation: only for birds within desired_separation
                if d > 0.0 && d <= bird_config.desired_separation {
                    // Unit direction away from the neighbor ((p - o) / d), with
                    // inverse-square weighting (/ d²) for a much stronger push at
                    // very close range: one division by d³, reusing d instead of
                    // a second square root in normalize().
                    sep_steer += (self.position - other.position) / (d * d * d);
                    sep_count += 1;
                }
            }

            // Finalize separation
            if sep_count > 0 {
                sep_steer /= sep_count as f32;
            }
            if sep_steer.magnitude() > 0.0 {
                sep_steer = sep_steer.normalize();
                sep_steer *= bird_config.max_speed;
                sep_steer -= self.velocity;
                clamp_magnitude(&mut sep_steer, bird_config.max_force);
            }

            // Finalize alignment
            ali_sum /= n as f32;
            if ali_sum.magnitude() > 0.0 {
                ali_sum = ali_sum.normalize();
                ali_sum *= bird_config.max_speed;
                ali_sum -= self.velocity;
                clamp_magnitude(&mut ali_sum, bird_config.max_force);
            }

            // Finalize cohesion
            coh_sum /= n as f32;
            coh_sum -= self.position;
            if coh_sum.magnitude() > 0.0 {
                coh_sum.normalize_mut();
                coh_sum *= bird_config.max_speed;
                coh_sum -= self.velocity;
                clamp_magnitude(&mut coh_sum, bird_config.max_force);
            }

            self.acceleration += sep_steer * bird_config.separation_multiplier;
            self.acceleration += ali_sum * bird_config.alignment_multiplier;
            self.acceleration += coh_sum * bird_config.cohesion_multiplier;
        }

        // Physics update, scaled to the elapsed number of 60 Hz frames.
        clamp_magnitude(&mut self.acceleration, bird_config.max_force);
        self.velocity += 0.5 * (self.acceleration * (time_step * *time_step)) * frames;
        clamp_magnitude(&mut self.velocity, bird_config.max_speed);
        self.position += (*time_step * frames) * self.velocity;

        self.borders(bird_config, width, height);
    }

    fn borders(&mut self, bird_config: &BirdConfig, width: &f32, height: &f32) {
        let half_width = (width * 1.1) / 2.;
        let half_height = (height * 1.1) / 2.;
        let r = bird_config.bird_size * 1.5;
        if self.position.x + r < -half_width {
            self.position.x = half_width - r;
        }
        if self.position.y + r < -half_height {
            self.position.y = half_height - r;
        }
        if self.position.x + r > half_width + r {
            self.position.x = -half_width + r;
        }
        if self.position.y + r > half_height + r {
            self.position.y = -half_height + r;
        }
    }

    /// Returns 3 corner vertices as a fixed-size array (no heap allocation).
    ///
    /// The nose points along the heading; the two rear corners are the heading
    /// rotated by ±2.4 rad. Working with the unit heading vector instead of an
    /// angle avoids an atan2 and six sin/cos calls per bird per frame.
    #[inline]
    pub fn get_vertices(&self, bird_config: &BirdConfig) -> [Vector2<f32>; 3] {
        // cos(2.4) and sin(2.4).
        const SPREAD_COS: f32 = -0.737_393_7;
        const SPREAD_SIN: f32 = 0.675_463_2;
        let speed = self.velocity.magnitude();
        // A bird at rest faces +x, as atan2(0, 0) = 0 did.
        let heading = if speed > 0.0 {
            self.velocity / speed
        } else {
            Vector2::new(1.0, 0.0)
        };
        let rotated = |sign: f32| {
            Vector2::new(
                heading.x * SPREAD_COS - sign * heading.y * SPREAD_SIN,
                sign * heading.x * SPREAD_SIN + heading.y * SPREAD_COS,
            )
        };
        let r = bird_config.bird_size / 3.0_f32.sqrt();

        [
            heading * (r * 1.5) + self.position,
            rotated(1.0) * r + self.position,
            rotated(-1.0) * r + self.position,
        ]
    }
}
