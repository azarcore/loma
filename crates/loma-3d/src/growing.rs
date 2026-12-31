//! Plants on show: all of them simple at once, then with more leaves where
//! people look, a few shapes a frame.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use bevy::light::NotShadowCaster;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use loma_scene::{
    BARK, Cover, Level, Part, PlantInstance, PlantLook, Rgba, ShapeKey, choose_levels, parts,
    plant_shape, proportion,
};

use crate::land::{Patterns, grown};

/// Triangles of plants, hedge leaves and grass in the picture, at most: for
/// computers, and for phones and tablets.
pub const FULL_BUDGET: u32 = 1_500_000;
pub const LIGHT_BUDGET: u32 = 300_000;
/// Making shapes takes about this much of a frame.
const MAKING: Duration = Duration::from_millis(8);
/// How tall a thing 1 m high is in the picture from 1 m away is 1 / this.
const VIEW: f32 = 0.83;

/// A plant and the pieces that show it.
struct Shown {
    pieces: Vec<(Part, Entity)>,
    /// Its shapes at the lowest level; the others differ in that only.
    key: ShapeKey,
    middle: Vec3,
    size: f32,
}

impl Shown {
    fn keys(&self, level: Level) -> impl Iterator<Item = ShapeKey> {
        let key = self.key;
        let parts = self.pieces.iter().map(|(part, _)| *part);
        parts.map(move |part| ShapeKey { part, level, ..key })
    }
}

#[derive(Resource)]
pub struct Garden {
    budget: u32,
    shapes: HashMap<ShapeKey, Handle<Mesh>>,
    /// Shapes still to make, for the largest plants first.
    waiting: VecDeque<ShapeKey>,
    plants: Vec<Shown>,
    looks: Vec<PlantLook>,
    /// The level each plant should have, and the one it has.
    wanted: Vec<Level>,
    levels: Vec<Level>,
    /// Triangles left for plants, once hedges and lawns have theirs.
    left: u32,
    /// Where the camera was when the levels were chosen.
    seen_from: Option<Vec3>,
}

impl Garden {
    pub fn new(budget: u32) -> Garden {
        Garden {
            budget,
            shapes: HashMap::new(),
            waiting: VecDeque::new(),
            plants: vec![],
            looks: vec![],
            wanted: vec![],
            levels: vec![],
            left: budget,
            seen_from: None,
        }
    }

    /// Whether every plant is as leafy as it should be.
    pub fn all_grown(&self) -> bool {
        self.waiting.is_empty() && self.wanted == self.levels && self.seen_from.is_some()
    }

    fn shape(&mut self, key: ShapeKey, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        let shapes = &mut self.shapes;
        let make = || meshes.add(grown(&plant_shape(key)));
        shapes.entry(key).or_insert_with(make).clone()
    }

    /// Show these plants, hedge leaves and grass instead of the last ones.
    pub fn show(
        &mut self,
        (plants, cover): (&[PlantInstance], &[Cover]),
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        patterns: &Patterns,
        mark: impl Bundle + Copy,
    ) {
        let mut colors: HashMap<[u8; 3], Handle<StandardMaterial>> = HashMap::new();
        let mut material = |[r, g, b, _]: Rgba| {
            let key = [r, g, b].map(|v| (v * 255.0).round() as u8);
            let new = || {
                materials.add(StandardMaterial {
                    reflectance: 0.3,
                    ..patterns.plain_material(Color::srgb(r, g, b), 0.95)
                })
            };
            colors.entry(key).or_insert_with(new).clone()
        };
        for c in cover {
            let shape = Mesh3d(meshes.add(grown(&c.shape)));
            let mut entity = commands.spawn((
                shape,
                MeshMaterial3d(material(c.color)),
                Transform::default(),
                mark,
            ));
            if !c.shadows {
                entity.insert(NotShadowCaster);
            }
        }
        let covered: u32 = cover.iter().map(|c| c.shape.triangles()).sum();
        self.left = self.budget.saturating_sub(covered);
        self.waiting.clear();
        self.plants.clear();
        self.looks = plants.iter().map(|p| p.look).collect();
        for p in plants {
            let tall = proportion(p.spread, p.height);
            let base = Vec3::from_array(p.position);
            let placed = Transform::from_translation(base)
                .with_rotation(Quat::from_rotation_y(p.turn))
                .with_scale(Vec3::new(p.spread, p.height / tall.tall(), p.spread));
            let key = |part| ShapeKey {
                part,
                tall,
                variant: p.variant,
                level: Level::Low,
            };
            let mut pieces = vec![];
            for part in parts(&p.look) {
                let color = match part {
                    Part::Leaves(..) => p.look.leaf,
                    Part::Wood(_) => BARK,
                    Part::Bloom(..) => p.look.bloom.map_or(p.look.leaf, |(_, c)| c),
                };
                let shape = self.shape(key(part), meshes);
                let piece = (Mesh3d(shape), MeshMaterial3d(material(color)), placed, mark);
                pieces.push((part, commands.spawn(piece).id()));
            }
            self.plants.push(Shown {
                key: key(pieces[0].0),
                pieces,
                middle: base + Vec3::Y * (p.height / 2.0),
                size: p.height.max(p.spread),
            });
        }
        self.levels = vec![Level::Low; plants.len()];
        self.wanted = self.levels.clone();
        self.seen_from = None;
        // shapes that none of these plants has at any level
        let used: HashSet<ShapeKey> = self
            .plants
            .iter()
            .flat_map(|p| p.keys(Level::Low))
            .collect();
        self.shapes.retain(|key, _| {
            used.contains(&ShapeKey {
                level: Level::Low,
                ..*key
            })
        });
    }

    /// Choose how leafy each plant is, seen from here, and queue what is
    /// missing.
    fn choose(&mut self, from: Vec3) {
        if self.seen_from == Some(from) {
            return;
        }
        self.seen_from = Some(from);
        let sizes = self.plants.iter();
        let sizes: Vec<f32> = sizes
            .map(|p| p.size / (p.middle.distance(from).max(0.1) * VIEW))
            .collect();
        let wanted = choose_levels(&self.looks, &sizes, &self.wanted, self.left);
        if wanted == self.wanted {
            return;
        }
        self.wanted = wanted;
        let mut order: Vec<usize> = (0..self.plants.len()).collect();
        order.sort_by(|a, b| sizes[*b].total_cmp(&sizes[*a]));
        self.waiting.clear();
        let mut queued = HashSet::new();
        for i in order {
            for key in self.plants[i].keys(self.wanted[i]) {
                if !self.shapes.contains_key(&key) && queued.insert(key) {
                    self.waiting.push_back(key);
                }
            }
        }
    }

    /// Make some of the shapes waiting.
    fn make(&mut self, meshes: &mut Assets<Mesh>) {
        let start = Instant::now();
        while let Some(key) = self.waiting.pop_front() {
            self.shape(key, meshes);
            if start.elapsed() >= MAKING {
                break;
            }
        }
    }

    /// Put plants at the level they should have once all its shapes are made.
    /// True if any changed.
    fn swap(&mut self, pieces: &mut Query<&mut Mesh3d>) -> bool {
        let mut changed = false;
        for (i, plant) in self.plants.iter().enumerate() {
            if self.levels[i] == self.wanted[i] {
                continue;
            }
            let keys = plant.keys(self.wanted[i]);
            let made: Option<Vec<_>> = keys.map(|k| self.shapes.get(&k).cloned()).collect();
            let Some(made) = made else { continue };
            for ((_, entity), shape) in plant.pieces.iter().zip(made) {
                if let Ok(mut mesh) = pieces.get_mut(*entity) {
                    mesh.0 = shape;
                }
            }
            self.levels[i] = self.wanted[i];
            changed = true;
        }
        changed
    }

    /// One frame's work, for a camera at `from`; new shapes only if `making`.
    /// True if there is something new to draw, or more to make.
    pub fn grow(
        &mut self,
        (from, making): (Vec3, bool),
        meshes: &mut Assets<Mesh>,
        pieces: &mut Query<&mut Mesh3d>,
    ) -> bool {
        self.choose(from);
        if self.all_grown() {
            return false;
        }
        if making {
            self.make(meshes);
        }
        self.swap(pieces) || !self.waiting.is_empty()
    }
}
