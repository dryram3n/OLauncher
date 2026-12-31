use crate::models::{EffectsConfig, ThemeConfig};
use crate::theme::rgb_f32;
use bytemuck::{Pod, Zeroable};
use eframe::egui::{self, PaintCallback, Rect};
use eframe::egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu;
use std::num::NonZeroU64;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BackdropUniforms {
    resolution: [f32; 2],
    time: f32,
    style: u32,
    bg: [f32; 3],
    intensity: f32,
    accent: [f32; 3],
    vignette: f32,
    accent2: [f32; 3],
    grain: f32,
    hero_tint: [f32; 3],
    hero_strength: f32,
    pointer: [f32; 2],
    _pad: [f32; 2],
}

const SHADER_WGSL: &str = r#"
struct Uniforms {
    resolution: vec2<f32>,
    time: f32,
    style: u32,
    bg: vec3<f32>,
    intensity: f32,
    accent: vec3<f32>,
    vignette: f32,
    accent2: vec3<f32>,
    grain: f32,
    hero_tint: vec3<f32>,
    hero_strength: f32,
    pointer: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0)
    );
    let p = positions[idx];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let sm = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, sm.x), mix(c, d, sm.x), sm.y);
}

fn fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var val = 0.0;
    var amp = 0.5;
    for (var i = 0; i < 4; i++) {
        val += amp * noise(p);
        p = p * 2.03 + vec2<f32>(17.1, 31.7);
        amp *= 0.5;
    }
    return val;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let aspect = max(u.resolution.x, 1.0) / max(u.resolution.y, 1.0);
    let p = vec2<f32>((uv.x - 0.5) * aspect, uv.y - 0.5);
    let t = u.time;
    var col = u.bg;

    let ptr_uv = vec2<f32>(u.pointer.x, u.pointer.y);
    let ptr_p = vec2<f32>((ptr_uv.x - 0.5) * aspect, ptr_uv.y - 0.5);
    let ptr_dist = length(p - ptr_p);
    let ptr_glow = exp(-ptr_dist * 3.8) * 0.14 * u.intensity;

    if (u.style == 1u) {
        // Obsidian Glow: calm breathing radial orbs + silk diagonal sheen
        let c1 = vec2<f32>(sin(t * 0.18) * 0.35 * aspect, cos(t * 0.13) * 0.25 - 0.15);
        let c2 = vec2<f32>(cos(t * 0.14 + 2.0) * 0.42 * aspect, sin(t * 0.16 + 1.0) * 0.30 + 0.2);
        let g1 = exp(-dot(p - c1, p - c1) * 2.3);
        let g2 = exp(-dot(p - c2, p - c2) * 2.6);
        let sheen = smoothstep(0.0, 1.0, 0.5 + 0.5 * sin((p.x * 1.6 - p.y * 1.1) * 2.2 + t * 0.22));
        col += u.accent * g1 * 0.16 * u.intensity;
        col += u.accent2 * g2 * 0.13 * u.intensity;
        col += mix(u.accent, u.accent2, sheen) * pow(sheen, 8.0) * 0.03 * u.intensity;
    } else if (u.style == 2u) {
        // Aurora Drift: layered organic horizon waves
        let n1 = fbm(vec2<f32>(uv.x * 3.2 + t * 0.08, uv.y * 1.8 - t * 0.04));
        let wave1 = exp(-pow((uv.y - 0.32 - (n1 - 0.5) * 0.28) * 3.8, 2.0));
        let n2 = fbm(vec2<f32>(uv.x * 2.6 - t * 0.06 + 4.1, uv.y * 2.2 + t * 0.03));
        let wave2 = exp(-pow((uv.y - 0.56 - (n2 - 0.5) * 0.32) * 3.4, 2.0));
        col += u.accent * wave1 * 0.20 * u.intensity;
        col += u.accent2 * wave2 * 0.16 * u.intensity;
    } else if (u.style == 3u) {
        // Cyber Grid: crisp perspective floor grid + subtle scanline
        let horizon = 0.42;
        if (uv.y > horizon) {
            let depth = max(uv.y - horizon, 0.008);
            let gx = p.x / depth;
            let gy = 0.45 / depth + t * 0.9;
            let line_x = abs(fract(gx * 0.9 + 0.5) - 0.5);
            let line_y = abs(fract(gy * 0.6 + 0.5) - 0.5);
            let grid_x = 1.0 - smoothstep(0.0, 0.026 / depth * 0.22 + 0.012, line_x);
            let grid_y = 1.0 - smoothstep(0.0, 0.028, line_y);
            let grid = max(grid_x, grid_y);
            let fade = smoothstep(0.0, 0.38, uv.y - horizon) * (1.0 - smoothstep(0.25, 0.68, uv.y - horizon) * 0.3);
            col += mix(u.accent2, u.accent, smoothstep(0.0, 0.5, uv.y - horizon)) * grid * fade * 0.24 * u.intensity;
        }
        let h_glow = exp(-abs(uv.y - horizon) * 18.0);
        col += u.accent * h_glow * 0.18 * u.intensity;
        let scan = 0.96 + 0.04 * sin(uv.y * u.resolution.y * 1.15);
        col *= mix(1.0, scan, 0.5 * u.intensity);
    } else if (u.style == 4u) {
        // Warm Pulse: cozy editorial soft glow
        let drift = vec2<f32>(sin(t * 0.11) * 0.18, cos(t * 0.09) * 0.12);
        let r = length(p - drift);
        let breath = 0.86 + 0.14 * sin(t * 0.55);
        col += u.accent * exp(-r * 1.9) * 0.19 * breath * u.intensity;
        col += u.accent2 * exp(-length(p + vec2<f32>(0.55, -0.35)) * 2.2) * 0.12 * u.intensity;
    } else if (u.style == 5u) {
        // Liquid Metal: silky flowing fbm highlights
        let q = vec2<f32>(fbm(p * 2.0 + t * 0.07), fbm(p * 2.0 + vec2<f32>(5.2, 1.3) - t * 0.05));
        let r = fbm(p * 2.8 + 2.4 * q + vec2<f32>(1.7, 9.2) + t * 0.04);
        let spec = pow(clamp(r, 0.0, 1.0), 3.0);
        col += mix(u.accent2, u.accent, q.x) * spec * 0.24 * u.intensity;
    } else if (u.style == 6u) {
        // Void Pulse: concentric radar ripples drifting calmly
        let d = length(p);
        let ring = smoothstep(0.06, 0.0, abs(fract(d * 2.2 - t * 0.14) - 0.5));
        let halo = exp(-d * 1.8);
        col += mix(u.accent2, u.accent, halo) * ring * halo * 0.22 * u.intensity;
        col += u.accent * exp(-d * 2.8) * 0.08 * u.intensity;
    } else if (u.style == 7u) {
        // Prism Wave: soft dual diagonal interference ribbons
        let w1 = 0.5 + 0.5 * sin(p.x * 3.8 + p.y * 2.4 + t * 0.35 + fbm(p * 1.4) * 2.2);
        let w2 = 0.5 + 0.5 * cos(p.x * 2.5 - p.y * 3.4 - t * 0.28);
        let band = pow(w1 * w2, 1.8);
        col += mix(u.accent, u.accent2, w2) * band * 0.24 * u.intensity;
    } else if (u.style == 8u) {
        // Signal Lines: architectural minimal contour scanlines
        let wave = sin(p.x * 2.4 + t * 0.18) * 0.05;
        let ly = abs(fract((uv.y + wave) * 22.0) - 0.5);
        let line = 1.0 - smoothstep(0.0, 0.055, ly);
        let fade = 0.35 + 0.65 * sin(uv.x * 3.14159);
        col += mix(u.accent2, u.accent, uv.y) * line * fade * 0.11 * u.intensity;
    }

    // Hero game mood tint
    if (u.hero_strength > 0.001) {
        let hero_falloff = exp(-length(p - vec2<f32>(0.0, -0.18)) * 1.5);
        col += u.hero_tint * hero_falloff * u.hero_strength * 0.34;
    }

    // Soft pointer light interaction
    if (u.style != 0u) {
        col += u.accent * ptr_glow;
    }

    // Vignette
    let vig_dist = length((uv - 0.5) * vec2<f32>(1.35, 1.15));
    let vig = 1.0 - smoothstep(0.32, 0.96, vig_dist) * u.vignette * 0.72;
    col *= vig;

    // Subtle dithering / film grain (eliminates banding on dark obsidian gradients!)
    let g = (hash21(in.pos.xy + vec2<f32>(fract(t) * 113.0, fract(t * 1.7) * 271.0)) - 0.5);
    col += g * (0.006 + u.grain * 0.06);

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

struct BackdropGpuResources {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform_buffer: wgpu::Buffer,
}

pub struct BackdropCallback {
    uniforms: BackdropUniforms,
}

impl BackdropCallback {
    pub fn new(
        rect: Rect,
        time: f32,
        theme: &ThemeConfig,
        effects: &EffectsConfig,
        hero_tint: [u8; 3],
        hero_blend: f32,
        pointer_norm: [f32; 2],
    ) -> Self {
        Self {
            uniforms: BackdropUniforms {
                resolution: [rect.width().max(1.0), rect.height().max(1.0)],
                // Wrap periodically so f32 shader math stays crisp over multi-day sessions
                time: (time * effects.shader_speed.clamp(0.0, 3.0)).rem_euclid(3600.0),
                style: effects.shader_style.index(),
                bg: rgb_f32(theme.bg),
                intensity: effects.shader_intensity.clamp(0.0, 1.6),
                accent: rgb_f32(theme.accent),
                vignette: effects.vignette.clamp(0.0, 1.0),
                accent2: rgb_f32(theme.accent_secondary),
                grain: effects.film_grain.clamp(0.0, 1.0),
                hero_tint: rgb_f32(hero_tint),
                hero_strength: (hero_blend * effects.hero_tint_strength).clamp(0.0, 1.0),
                pointer: pointer_norm,
                _pad: [0.0, 0.0],
            },
        }
    }
}

impl CallbackTrait for BackdropCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(res) = callback_resources.get::<BackdropGpuResources>() {
            queue.write_buffer(&res.uniform_buffer, 0, bytemuck::bytes_of(&self.uniforms));
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        if let Some(res) = callback_resources.get::<BackdropGpuResources>() {
            render_pass.set_pipeline(&res.pipeline);
            render_pass.set_bind_group(0, &res.bind_group, &[]);
            render_pass.draw(0..3, 0..1);
        }
    }
}

pub fn init_backdrop_pipeline(cc: &eframe::CreationContext<'_>) -> bool {
    let Some(render_state) = cc.wgpu_render_state.as_ref() else {
        return false;
    };
    let device = &render_state.device;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("olauncher_backdrop_shader"),
        source: wgpu::ShaderSource::Wgsl(SHADER_WGSL.into()),
    });

    let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("olauncher_backdrop_uniforms"),
        size: std::mem::size_of::<BackdropUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("olauncher_backdrop_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: NonZeroU64::new(std::mem::size_of::<BackdropUniforms>() as u64),
            },
            count: None,
        }],
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("olauncher_backdrop_bg"),
        layout: &bind_group_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform_buffer.as_entire_binding(),
        }],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("olauncher_backdrop_pl"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });

    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("olauncher_backdrop_pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(render_state.target_format.into())],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    render_state
        .renderer
        .write()
        .callback_resources
        .insert(BackdropGpuResources {
            pipeline,
            bind_group,
            uniform_buffer,
        });
    true
}

pub struct BackdropParams<'a> {
    pub rect: Rect,
    pub time: f32,
    pub theme: &'a ThemeConfig,
    pub effects: &'a EffectsConfig,
    pub hero_tint: [u8; 3],
    pub hero_blend: f32,
    pub pointer_norm: [f32; 2],
    pub shader_ready: bool,
}

pub fn paint_backdrop(painter: &egui::Painter, params: BackdropParams<'_>) {
    if !params.shader_ready {
        painter.rect_filled(params.rect, 0.0, crate::theme::rgb(params.theme.bg));
        return;
    }
    let cb = BackdropCallback::new(
        params.rect,
        params.time,
        params.theme,
        params.effects,
        params.hero_tint,
        params.hero_blend,
        params.pointer_norm,
    );
    painter.add(PaintCallback {
        rect: params.rect,
        callback: std::sync::Arc::new(cb),
    });
}
