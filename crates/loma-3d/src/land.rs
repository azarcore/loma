//! What surfaces are covered with, and the sky over them.

use std::collections::{HashMap, VecDeque};
use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::Affine2;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use loma_scene::{MeshData, Pattern, Rgba, SurfaceKind, Texture, on_surface, pattern, texture};

/// A surface that gets (or has) a pattern.
#[derive(Component)]
pub struct Covered {
    pattern: Pattern,
    color: Rgba,
}

/// A pattern's pictures on the graphics card, and how to colour them.
struct Made {
    color: Handle<Image>,
    normal: Handle<Image>,
    /// Its pixels are handed over; it still knows its average colour.
    texture: Texture,
}

/// The patterns made so far, kept for the next design, and those still to
/// make. A surface is plain, in its own colour, until its pattern is there.
#[derive(Resource)]
pub struct Patterns {
    size: u32,
    /// One-pixel pictures that change nothing. Plain surfaces have them, so
    /// the graphics card needn't prepare anew when the real ones come.
    plain: (Handle<Image>, Handle<Image>),
    made: HashMap<Pattern, Made>,
    waiting: VecDeque<Pattern>,
}

fn picture(size: u32, levels: u32, data: Vec<u8>, format: TextureFormat) -> Image {
    let extent = Extent3d {
        width: size,
        height: size,
        depth_or_array_layers: 1,
    };
    let usage = RenderAssetUsages::RENDER_WORLD;
    let mut image = Image::new_uninit(extent, TextureDimension::D2, format, usage);
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}

const COLORS: TextureFormat = TextureFormat::Rgba8UnormSrgb;
const BUMPS: TextureFormat = TextureFormat::Rgba8Unorm;

fn roughness(p: Pattern) -> f32 {
    match p {
        Pattern::Ripples => 0.06,
        Pattern::Tiles => 0.35,
        Pattern::Boards | Pattern::Grain => 0.5,
        Pattern::Slabs => 0.75,
        Pattern::Cladding | Pattern::Blocks => 0.85,
        _ => 1.0,
    }
}

impl Patterns {
    pub fn new(size: u32, images: &mut Assets<Image>) -> Patterns {
        let mut dot = |c: [u8; 4], format| images.add(picture(1, 1, c.to_vec(), format));
        Patterns {
            size,
            plain: (dot([255; 4], COLORS), dot([128, 128, 255, 255], BUMPS)),
            made: HashMap::new(),
            waiting: VecDeque::new(),
        }
    }

    /// Whether every pattern the design needs is made.
    pub fn all_made(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Queue what these surfaces need, and drop what only the last ones did.
    pub fn need(&mut self, meshes: &[MeshData]) {
        self.waiting.clear();
        for (p, _) in meshes.iter().filter_map(|m| pattern(m.kind)) {
            if !self.made.contains_key(&p) && !self.waiting.contains(&p) {
                self.waiting.push_back(p);
            }
        }
    }

    /// Make the next pattern waiting, if any, and tell which.
    pub fn make_one(&mut self, images: &mut Assets<Image>) -> Option<Pattern> {
        let p = self.waiting.pop_front()?;
        let mut t = texture(p, self.size);
        let (color, normal) = (std::mem::take(&mut t.color), std::mem::take(&mut t.normal));
        let made = Made {
            color: images.add(picture(t.size, t.levels, color, COLORS)),
            normal: images.add(picture(t.size, t.levels, normal, BUMPS)),
            texture: t,
        };
        self.made.insert(p, made);
        Some(p)
    }

    /// Put a surface's pattern on its material, once it is made.
    pub fn cover(&self, surface: &Covered, mat: &mut StandardMaterial) {
        let Some(made) = self.made.get(&surface.pattern) else {
            return;
        };
        let [r, g, b] = made.texture.tint(surface.color);
        mat.base_color = Color::linear_rgb(r, g, b);
        mat.base_color_texture = Some(made.color.clone());
        mat.normal_map_texture = Some(made.normal.clone());
    }

    /// The material for a surface, and what it is covered with.
    pub fn material(&self, m: &MeshData) -> (StandardMaterial, Option<Covered>) {
        let [r, g, b, a] = m.color;
        let mut mat = StandardMaterial {
            base_color: Color::srgba(r, g, b, a),
            perceptual_roughness: 0.9,
            ..default()
        };
        if m.kind == SurfaceKind::Water {
            mat.reflectance = 0.6;
        }
        let Some((pattern, metres)) = pattern(m.kind) else {
            return (mat, None);
        };
        mat.perceptual_roughness = roughness(pattern);
        mat.uv_transform = Affine2::from_scale(Vec2::splat(1.0 / metres));
        mat.base_color_texture = Some(self.plain.0.clone());
        mat.normal_map_texture = Some(self.plain.1.clone());
        let surface = Covered {
            pattern,
            color: m.color,
        };
        self.cover(&surface, &mut mat);
        (mat, Some(surface))
    }
}

impl Covered {
    pub fn with(&self, p: Pattern) -> bool {
        self.pattern == p
    }
}

pub fn to_mesh(m: &MeshData) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.clone())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.clone())
    .with_inserted_indices(Indices::U32(m.indices.clone()));
    if pattern(m.kind).is_some() {
        let corners = m.positions.iter().zip(&m.normals);
        let (uvs, tangents): (Vec<_>, Vec<_>) = corners.map(|(p, n)| on_surface(*p, *n)).unzip();
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    }
    if !m.tints.is_empty() {
        let shades: Vec<[f32; 4]> = m.tints.iter().map(|t| [*t, *t, *t, 1.0]).collect();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, shades);
    }
    mesh
}

/// The sky is a ball this far away: past the haze, and before the camera
/// stops seeing (1,000 m).
const SKY_RADIUS: f32 = 950.0;
const AROUND: u32 = 32;
const UPWARDS: u32 = 32;

/// The height above the horizon (radians) of the sky ball's row `j`.
fn row_height(j: u32) -> f32 {
    (j as f32 / UPWARDS as f32 - 0.5) * PI
}

pub fn sky_ball() -> Mesh {
    let mut at = vec![];
    for j in 0..=UPWARDS {
        let up = row_height(j);
        at.extend((0..=AROUND).map(|i| {
            let a = i as f32 / AROUND as f32 * TAU;
            [up.cos() * a.cos(), up.sin(), up.cos() * a.sin()].map(|c| c * SKY_RADIUS)
        }));
    }
    let row = AROUND + 1;
    let squares = (0..UPWARDS).flat_map(|j| (0..AROUND).map(move |i| j * row + i));
    let corners = squares.flat_map(|a| [a, a + 1, a + row, a + 1, a + row + 1, a + row]);
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
    .with_inserted_indices(Indices::U32(corners.collect()));
    paint_sky(&mut mesh, Color::BLACK, Color::BLACK);
    mesh
}

/// Colour the sky from where it meets the land (`haze`) to overhead.
pub fn paint_sky(mesh: &mut Mesh, haze: Color, zenith: Color) {
    let (haze, zenith) = (haze.to_linear(), zenith.to_linear());
    let mut colors = vec![];
    for j in 0..=UPWARDS {
        let t = (row_height(j).max(0.0) / 0.9).min(1.0).powf(0.6);
        let c = haze.mix(&zenith, t).to_f32_array();
        colors.extend(std::iter::repeat_n(c, AROUND as usize + 1));
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
}
