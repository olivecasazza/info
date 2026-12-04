use nalgebra::Vector2;
use ordered_float::OrderedFloat;
// use nalgebra::Vector2;
// use ordered_float::OrderedFloat;
use wasm_bindgen::{prelude::*, throw_str};

// hashbrown + ahash: species are looked up once per bird per frame, and the
// std map's SipHash showed up in profiles for no benefit (ids are not
// attacker-controlled).
use bevy::utils::HashMap;

// use crate::utils::log;

use crate::utils::log;

use super::{
    bird::{Bird, NEIGHBOR_CAP},
    bird_config::BirdConfig,
};

#[wasm_bindgen]
pub struct Flock {
    birds: kd_tree::KdTree2<Bird>,
    configs: HashMap<String, BirdConfig>,
    rng: oorandom::Rand32,
    max_flock_size: usize,
}

#[wasm_bindgen]
impl Flock {
    #[wasm_bindgen(constructor)]
    pub fn new(max_flock_size: usize, seed: u64) -> Flock {
        Flock {
            max_flock_size,
            configs: HashMap::new(),
            birds: kd_tree::KdTree2::build_by_ordered_float(Vec::new()),
            rng: oorandom::Rand32::new(seed),
        }
    }

    #[wasm_bindgen(getter)]
    pub fn max_flock_size(&self) -> usize {
        self.max_flock_size
    }

    #[wasm_bindgen(setter)]
    pub fn set_max_flock_size(&mut self, new_max_flock_size: usize) {
        // if too many birds, remove randomly untill in size
        if new_max_flock_size < self.birds.len() {
            let mut new_birds = self.birds.to_vec();
            for _ in 0..new_birds.len() - new_max_flock_size {
                let idx = self.rng.rand_range(0..(new_birds.len()) as u32);
                new_birds.remove(idx as usize);
            }
            self.birds = kd_tree::KdTree2::build_by_key(new_birds, |bird, k| {
                ordered_float::OrderedFloat(bird.position[k])
            });
        }
        self.max_flock_size = new_max_flock_size;
    }

    #[wasm_bindgen(getter)]
    pub fn current_flock_size(&self) -> usize {
        self.birds.len()
    }

    pub fn add_bird(&mut self, config_id: String, pos_x: f32, pos_y: f32) {
        // check the config exists
        if !self.configs.contains_key(&config_id) {
            let err = format!(
                "cannot add bird to flock. config with id {} was not found in bird config hashmap",
                config_id
            );
            log(&err);
            throw_str(&err);
        }
        let position = Vector2::new(pos_x, pos_y);
        let velocity = Vector2::new(-self.rng.rand_float(), self.rng.rand_float());
        let acceleration = Vector2::new(-self.rng.rand_float(), self.rng.rand_float());
        // add bird to flock
        let mut new_birds = self.birds.to_vec();
        new_birds.push(Bird {
            position,
            velocity,
            acceleration,
            config_id: config_id.into(),
        });
        // if oversized remove one from the vector
        if new_birds.len() > self.max_flock_size {
            let idx = self.rng.rand_range(0..new_birds.len() as u32);
            new_birds.remove(idx as usize);
        }
        // rebuild tree
        self.birds = kd_tree::KdTree2::build_by_key(new_birds, |bird, k| {
            ordered_float::OrderedFloat(bird.position[k])
        });
    }

    pub fn add_bird_at_random_position(&mut self, config_id: String, width: f32, height: f32) {
        // generate some random params for bird
        let half_width = width / 2f32;
        let half_height = height / 2f32;
        let x = (self.rng.rand_float() * width) - half_width;
        let y = (self.rng.rand_float() * height) - half_height;
        self.add_bird(config_id, x, y);
    }

    pub fn insert_bird_config(&mut self, config_id: String, bird_config: BirdConfig) {
        self.configs.insert(config_id, bird_config);
    }

    pub fn remove_bird_config(&mut self, config_id: String) {
        self.configs.remove(&config_id);
    }

    // we could also pass a js closure that updates vertex buffer
    // todo: compare [but wasm **should** win]
    // js closure passed in should update
    // the flocks entity geometry
    // given the vertices passed.
    pub fn update(
        &mut self,
        width: f32,
        height: f32,
        time_step: f32,
        update_flock_geometry: &js_sys::Function,
    ) {
        let (vertices, colors) = self.step_collect_geometry(width, height, time_step, 1.0);

        let js_vertices = js_sys::Float32Array::from(vertices.as_slice());
        let js_colors = js_sys::Float32Array::from(colors.as_slice());
        let e = update_flock_geometry.call2(&JsValue::null(), &js_vertices, &js_colors);
        if e.is_err() {
            log("could not call js update vertex buffer function from rust");
        }
    }
}

impl Flock {
    /// Advance every bird one step and hand each one's triangle corners and
    /// species config to `emit`, in flock order.
    ///
    /// `frames` is how many 60 Hz frames of motion this step covers (see
    /// [`Bird::update_bird`]).
    pub fn step(
        &mut self,
        width: f32,
        height: f32,
        time_step: f32,
        frames: f32,
        mut emit: impl FnMut(&[Vector2<f32>; 3], &BirdConfig),
    ) {
        let mut new_flock: Vec<Bird> = Vec::with_capacity(self.birds.len());
        let mut neighbors = Vec::with_capacity(NEIGHBOR_CAP);
        let birds = self.birds.items();

        for bird in birds {
            if let Some(cfg) = self.configs.get(&*bird.config_id) {
                let mut bird = bird.clone();
                bird.update_bird(
                    birds,
                    cfg,
                    &width,
                    &height,
                    &time_step,
                    frames,
                    &mut neighbors,
                );
                emit(&bird.get_vertices(cfg), cfg);
                new_flock.push(bird);
            }
        }

        self.birds =
            kd_tree::KdTree2::build_by_key(new_flock, |bird, k| OrderedFloat(bird.position[k]));
    }

    /// [`Flock::step`], collected as flat arrays:
    /// - vertices: [x,y,0, x,y,0, x,y,0, ...] (3 corner vertices per bird)
    /// - colors:   [r,g,b, r,g,b, r,g,b, ...] (per vertex)
    pub fn step_collect_geometry(
        &mut self,
        width: f32,
        height: f32,
        time_step: f32,
        frames: f32,
    ) -> (Vec<f32>, Vec<f32>) {
        let num_birds = self.birds.len();
        let mut vertices: Vec<f32> = Vec::with_capacity(num_birds * 9);
        let mut colors: Vec<f32> = Vec::with_capacity(num_birds * 9);
        self.step(width, height, time_step, frames, |[v0, v1, v2], cfg| {
            vertices.extend_from_slice(&[v0.x, v0.y, 0., v1.x, v1.y, 0., v2.x, v2.y, 0.]);
            let rgb = [cfg.color_r, cfg.color_g, cfg.color_b];
            for _ in 0..3 {
                colors.extend_from_slice(&rgb);
            }
        });
        (vertices, colors)
    }
}
