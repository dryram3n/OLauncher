//! Lazy-decoded embedded Blender 3D sprites (roulette wheel layers, brand emblem, badge medallions)
//! plus a 4-vertex rotated `egui::Mesh` helper for smooth pivot-accurate rotation.

use crate::progression::BadgeTier;
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlenderSprite {
    WheelBezel,
    WheelRotorRing,
    WheelHub,
    WheelPointer,
    WheelSheen,
    BrandEmblem,
    TierBronze,
    TierSilver,
    TierGold,
    TierPlatinum,
    TierObsidian,
}

impl BlenderSprite {
    fn bytes(self) -> &'static [u8] {
        match self {
            BlenderSprite::WheelBezel => include_bytes!("../../assets/roulette/wheel_bezel.webp"),
            BlenderSprite::WheelRotorRing => {
                include_bytes!("../../assets/roulette/wheel_rotor_ring.webp")
            }
            BlenderSprite::WheelHub => include_bytes!("../../assets/roulette/wheel_hub.webp"),
            BlenderSprite::WheelPointer => {
                include_bytes!("../../assets/roulette/wheel_pointer.webp")
            }
            BlenderSprite::WheelSheen => include_bytes!("../../assets/roulette/wheel_sheen.webp"),
            BlenderSprite::BrandEmblem => {
                include_bytes!("../../assets/emblems/olauncher_emblem.webp")
            }
            BlenderSprite::TierBronze => include_bytes!("../../assets/emblems/tier_bronze.webp"),
            BlenderSprite::TierSilver => include_bytes!("../../assets/emblems/tier_silver.webp"),
            BlenderSprite::TierGold => include_bytes!("../../assets/emblems/tier_gold.webp"),
            BlenderSprite::TierPlatinum => {
                include_bytes!("../../assets/emblems/tier_platinum.webp")
            }
            BlenderSprite::TierObsidian => {
                include_bytes!("../../assets/emblems/tier_obsidian.webp")
            }
        }
    }

    fn name(self) -> &'static str {
        match self {
            BlenderSprite::WheelBezel => "bl_wheel_bezel",
            BlenderSprite::WheelRotorRing => "bl_wheel_rotor_ring",
            BlenderSprite::WheelHub => "bl_wheel_hub",
            BlenderSprite::WheelPointer => "bl_wheel_pointer",
            BlenderSprite::WheelSheen => "bl_wheel_sheen",
            BlenderSprite::BrandEmblem => "bl_brand_emblem",
            BlenderSprite::TierBronze => "bl_tier_bronze",
            BlenderSprite::TierSilver => "bl_tier_silver",
            BlenderSprite::TierGold => "bl_tier_gold",
            BlenderSprite::TierPlatinum => "bl_tier_platinum",
            BlenderSprite::TierObsidian => "bl_tier_obsidian",
        }
    }

    pub fn for_badge_tier(tier: BadgeTier) -> Option<Self> {
        match tier {
            BadgeTier::Locked => None,
            BadgeTier::Bronze => Some(BlenderSprite::TierBronze),
            BadgeTier::Silver => Some(BlenderSprite::TierSilver),
            BadgeTier::Gold => Some(BlenderSprite::TierGold),
            BadgeTier::Platinum => Some(BlenderSprite::TierPlatinum),
            BadgeTier::Obsidian => Some(BlenderSprite::TierObsidian),
        }
    }
}

#[derive(Default)]
pub struct BlenderAssets {
    textures: HashMap<BlenderSprite, TextureHandle>,
}

impl BlenderAssets {
    pub fn get(&mut self, ctx: &egui::Context, sprite: BlenderSprite) -> Option<&TextureHandle> {
        if let std::collections::hash_map::Entry::Vacant(e) = self.textures.entry(sprite) {
            let img = image::load_from_memory(sprite.bytes()).ok()?.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let color_image = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            let tex = ctx.load_texture(sprite.name(), color_image, TextureOptions::LINEAR);
            e.insert(tex);
        }
        self.textures.get(&sprite)
    }

    pub fn clear_cache(&mut self) {
        self.textures.clear();
    }
}

/// Draw a textured quad rotated around `pivot_uv` (in `[0..1, 0..1]`), placing that pivot at `pivot_screen`.
pub fn draw_rotated_sprite(
    painter: &egui::Painter,
    tex: &TextureHandle,
    pivot_screen: Pos2,
    size: Vec2,
    angle_rad: f32,
    pivot_uv: [f32; 2],
    tint: Color32,
) {
    let (s, c) = angle_rad.sin_cos();
    let ox = pivot_uv[0] * size.x;
    let oy = pivot_uv[1] * size.y;
    let corners = [
        (Vec2::new(-ox, -oy), egui::pos2(0.0, 0.0)),
        (Vec2::new(size.x - ox, -oy), egui::pos2(1.0, 0.0)),
        (Vec2::new(size.x - ox, size.y - oy), egui::pos2(1.0, 1.0)),
        (Vec2::new(-ox, size.y - oy), egui::pos2(0.0, 1.0)),
    ];
    let mut mesh = Mesh::with_texture(tex.id());
    for (local, uv) in corners {
        let rx = local.x * c - local.y * s;
        let ry = local.x * s + local.y * c;
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(pivot_screen.x + rx, pivot_screen.y + ry),
            uv,
            color: tint,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

pub fn draw_sprite_rect(painter: &egui::Painter, tex: &TextureHandle, rect: Rect, tint: Color32) {
    let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    painter.image(tex.id(), rect, uv, tint);
}
