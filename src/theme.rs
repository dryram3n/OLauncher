use crate::models::{EffectsConfig, ParticleStyle, ShaderStyle, SoundProfile, ThemeConfig};
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Stroke, Visuals};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Copy)]
pub struct FontOption {
    pub id: &'static str,
    pub label: &'static str,
    pub regular_paths: &'static [&'static str],
    pub bold_paths: &'static [&'static str],
    pub unlock_level: u32,
}

pub const FONT_CATALOG: &[FontOption] = &[
    FontOption {
        id: "segoe_ui",
        label: "Segoe UI",
        regular_paths: &[
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\SegUIVar.ttf",
        ],
        bold_paths: &[
            r"C:\Windows\Fonts\seguisb.ttf",
            r"C:\Windows\Fonts\segoeuib.ttf",
        ],
        unlock_level: 1,
    },
    FontOption {
        id: "arial",
        label: "Arial",
        regular_paths: &[r"C:\Windows\Fonts\arial.ttf"],
        bold_paths: &[r"C:\Windows\Fonts\arialbd.ttf"],
        unlock_level: 1,
    },
    FontOption {
        id: "bahnschrift",
        label: "Bahnschrift",
        regular_paths: &[r"C:\Windows\Fonts\bahnschrift.ttf"],
        bold_paths: &[r"C:\Windows\Fonts\bahnschrift.ttf"],
        unlock_level: 3,
    },
    FontOption {
        id: "calibri",
        label: "Calibri",
        regular_paths: &[r"C:\Windows\Fonts\calibri.ttf"],
        bold_paths: &[r"C:\Windows\Fonts\calibrib.ttf"],
        unlock_level: 5,
    },
    FontOption {
        id: "trebuchet",
        label: "Trebuchet MS",
        regular_paths: &[r"C:\Windows\Fonts\trebuc.ttf"],
        bold_paths: &[r"C:\Windows\Fonts\trebucbd.ttf"],
        unlock_level: 7,
    },
    FontOption {
        id: "verdana",
        label: "Verdana",
        regular_paths: &[r"C:\Windows\Fonts\verdana.ttf"],
        bold_paths: &[r"C:\Windows\Fonts\verdanab.ttf"],
        unlock_level: 9,
    },
    FontOption {
        id: "consolas",
        label: "Consolas Mono",
        regular_paths: &[r"C:\Windows\Fonts\consola.ttf"],
        bold_paths: &[r"C:\Windows\Fonts\consolab.ttf"],
        unlock_level: 12,
    },
    FontOption {
        id: "georgia",
        label: "Georgia Serif",
        regular_paths: &[r"C:\Windows\Fonts\georgia.ttf"],
        bold_paths: &[r"C:\Windows\Fonts\georgiab.ttf"],
        unlock_level: 15,
    },
    FontOption {
        id: "cambria",
        label: "Cambria",
        regular_paths: &[r"C:\Windows\Fonts\cambria.ttc"],
        bold_paths: &[r"C:\Windows\Fonts\cambriab.ttf"],
        unlock_level: 18,
    },
    FontOption {
        id: "palatino",
        label: "Palatino",
        regular_paths: &[r"C:\Windows\Fonts\pala.ttf"],
        bold_paths: &[r"C:\Windows\Fonts\palab.ttf"],
        unlock_level: 24,
    },
];

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn rgba(c: [u8; 3], alpha: f32) -> Color32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
}

pub fn rgb_f32(c: [u8; 3]) -> [f32; 3] {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
    ]
}

pub fn rgb_to_hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub fn parse_hex_color(hex: &str) -> Option<[u8; 3]> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

pub fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * k).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * k).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * k).round() as u8,
    ]
}

pub fn preset_obsidian() -> ThemeConfig {
    ThemeConfig {
        preset_name: "Obsidian Minimal".to_string(),
        bg: [10, 11, 14],
        surface: [17, 19, 24],
        surface_elevated: [25, 28, 36],
        text: [236, 240, 246],
        text_muted: [132, 141, 158],
        accent: [108, 224, 255],
        accent_secondary: [134, 128, 255],
        glow: [76, 198, 245],
        border: [52, 60, 76],
        card_radius: 12.0,
        ui_scale: 1.0,
        card_spacing: 14.0,
        border_opacity: 0.48,
        surface_opacity: 0.88,
        show_card_badges: true,
        show_drive_badges: true,
        show_hero_spotlight: true,
        glow_intensity: 0.65,
    }
}

pub fn preset_cyber() -> ThemeConfig {
    ThemeConfig {
        preset_name: "Cyber Kinetic".to_string(),
        bg: [7, 8, 18],
        surface: [14, 16, 32],
        surface_elevated: [22, 26, 50],
        text: [236, 244, 255],
        text_muted: [126, 140, 182],
        accent: [255, 62, 152],
        accent_secondary: [46, 232, 255],
        glow: [255, 62, 152],
        border: [72, 62, 124],
        card_radius: 6.0,
        ui_scale: 1.0,
        card_spacing: 14.0,
        border_opacity: 0.62,
        surface_opacity: 0.86,
        show_card_badges: true,
        show_drive_badges: true,
        show_hero_spotlight: true,
        glow_intensity: 0.92,
    }
}

pub fn preset_warm_editorial() -> ThemeConfig {
    ThemeConfig {
        preset_name: "Warm Editorial".to_string(),
        bg: [18, 15, 13],
        surface: [28, 23, 20],
        surface_elevated: [40, 33, 28],
        text: [246, 238, 224],
        text_muted: [164, 148, 132],
        accent: [242, 174, 88],
        accent_secondary: [224, 114, 84],
        glow: [242, 156, 72],
        border: [86, 70, 56],
        card_radius: 14.0,
        ui_scale: 1.0,
        card_spacing: 16.0,
        border_opacity: 0.45,
        surface_opacity: 0.92,
        show_card_badges: true,
        show_drive_badges: false,
        show_hero_spotlight: true,
        glow_intensity: 0.55,
    }
}

pub fn preset_frost_glass() -> ThemeConfig {
    ThemeConfig {
        preset_name: "Frost Glass".to_string(),
        bg: [13, 18, 26],
        surface: [24, 34, 48],
        surface_elevated: [36, 50, 68],
        text: [240, 246, 252],
        text_muted: [152, 170, 192],
        accent: [154, 212, 255],
        accent_secondary: [122, 240, 210],
        glow: [142, 206, 255],
        border: [110, 146, 186],
        card_radius: 16.0,
        ui_scale: 1.0,
        card_spacing: 16.0,
        border_opacity: 0.36,
        surface_opacity: 0.68,
        show_card_badges: true,
        show_drive_badges: true,
        show_hero_spotlight: true,
        glow_intensity: 0.72,
    }
}

pub fn preset_graphite_emerald() -> ThemeConfig {
    ThemeConfig {
        preset_name: "Graphite Emerald".to_string(),
        bg: [11, 13, 12],
        surface: [18, 22, 20],
        surface_elevated: [26, 33, 30],
        text: [232, 242, 236],
        text_muted: [128, 150, 138],
        accent: [82, 232, 156],
        accent_secondary: [148, 216, 255],
        glow: [68, 214, 144],
        border: [50, 74, 62],
        card_radius: 10.0,
        ui_scale: 1.0,
        card_spacing: 14.0,
        border_opacity: 0.5,
        surface_opacity: 0.88,
        show_card_badges: true,
        show_drive_badges: true,
        show_hero_spotlight: true,
        glow_intensity: 0.62,
    }
}

pub fn preset_monochrome_ink() -> ThemeConfig {
    ThemeConfig {
        preset_name: "Monochrome Ink".to_string(),
        bg: [8, 8, 9],
        surface: [16, 16, 18],
        surface_elevated: [26, 26, 30],
        text: [244, 244, 246],
        text_muted: [138, 138, 146],
        accent: [236, 236, 242],
        accent_secondary: [162, 162, 174],
        glow: [220, 224, 235],
        border: [64, 64, 72],
        card_radius: 8.0,
        ui_scale: 1.0,
        card_spacing: 14.0,
        border_opacity: 0.44,
        surface_opacity: 0.94,
        show_card_badges: true,
        show_drive_badges: false,
        show_hero_spotlight: true,
        glow_intensity: 0.35,
    }
}

pub fn all_builtin_presets() -> &'static [(ThemeConfig, ShaderStyle, ParticleStyle, SoundProfile)] {
    static PRESETS: OnceLock<Vec<(ThemeConfig, ShaderStyle, ParticleStyle, SoundProfile)>> =
        OnceLock::new();
    PRESETS
        .get_or_init(|| {
            vec![
                (
                    preset_obsidian(),
                    ShaderStyle::ObsidianGlow,
                    ParticleStyle::Dust,
                    SoundProfile::Flat,
                ),
                (
                    preset_cyber(),
                    ShaderStyle::CyberGrid,
                    ParticleStyle::Rain,
                    SoundProfile::Tactile,
                ),
                (
                    preset_warm_editorial(),
                    ShaderStyle::WarmPulse,
                    ParticleStyle::Embers,
                    SoundProfile::SoftMatte,
                ),
                (
                    preset_frost_glass(),
                    ShaderStyle::AuroraDrift,
                    ParticleStyle::Stars,
                    SoundProfile::Crisp,
                ),
                (
                    preset_graphite_emerald(),
                    ShaderStyle::LiquidMetal,
                    ParticleStyle::Fireflies,
                    SoundProfile::Flat,
                ),
                (
                    preset_monochrome_ink(),
                    ShaderStyle::ObsidianGlow,
                    ParticleStyle::Off,
                    SoundProfile::Crisp,
                ),
            ]
        })
        .as_slice()
}

#[allow(clippy::too_many_arguments)]
fn make_theme(
    name: &str,
    bg: [u8; 3],
    surface: [u8; 3],
    elev: [u8; 3],
    text: [u8; 3],
    muted: [u8; 3],
    accent: [u8; 3],
    accent2: [u8; 3],
    glow: [u8; 3],
    border: [u8; 3],
    radius: f32,
    glow_i: f32,
) -> ThemeConfig {
    ThemeConfig {
        preset_name: name.to_string(),
        bg,
        surface,
        surface_elevated: elev,
        text,
        text_muted: muted,
        accent,
        accent_secondary: accent2,
        glow,
        border,
        card_radius: radius,
        ui_scale: 1.0,
        card_spacing: 14.0,
        border_opacity: 0.48,
        surface_opacity: 0.88,
        show_card_badges: true,
        show_drive_badges: true,
        show_hero_spotlight: true,
        glow_intensity: glow_i,
    }
}

pub fn all_unlockable_presets() -> &'static [(ThemeConfig, ShaderStyle, ParticleStyle, SoundProfile)]
{
    static UNLOCKABLES: OnceLock<Vec<(ThemeConfig, ShaderStyle, ParticleStyle, SoundProfile)>> =
        OnceLock::new();
    UNLOCKABLES
        .get_or_init(|| {
            vec![
                (
                    make_theme(
                        "Midnight Sakura",
                        [14, 10, 16],
                        [24, 17, 27],
                        [36, 25, 40],
                        [248, 238, 246],
                        [160, 134, 158],
                        [255, 132, 186],
                        [164, 132, 255],
                        [255, 120, 180],
                        [82, 56, 86],
                        14.0,
                        0.72,
                    ),
                    ShaderStyle::AuroraDrift,
                    ParticleStyle::Snow,
                    SoundProfile::SoftMatte,
                ),
                (
                    make_theme(
                        "Nordic Slate",
                        [14, 18, 22],
                        [22, 28, 34],
                        [32, 40, 48],
                        [226, 234, 242],
                        [134, 150, 166],
                        [136, 192, 208],
                        [129, 161, 193],
                        [120, 180, 202],
                        [62, 76, 92],
                        10.0,
                        0.48,
                    ),
                    ShaderStyle::ObsidianGlow,
                    ParticleStyle::Snow,
                    SoundProfile::Flat,
                ),
                (
                    make_theme(
                        "Mint Terminal",
                        [8, 12, 11],
                        [14, 20, 18],
                        [20, 30, 27],
                        [224, 246, 236],
                        [116, 154, 138],
                        [76, 240, 178],
                        [52, 198, 212],
                        [66, 224, 164],
                        [42, 78, 66],
                        6.0,
                        0.68,
                    ),
                    ShaderStyle::SignalLines,
                    ParticleStyle::Rain,
                    SoundProfile::Tactile,
                ),
                (
                    make_theme(
                        "Solaris Gold",
                        [14, 12, 9],
                        [24, 20, 14],
                        [36, 30, 20],
                        [248, 242, 228],
                        [164, 148, 122],
                        [246, 196, 86],
                        [238, 128, 72],
                        [246, 186, 72],
                        [86, 70, 44],
                        12.0,
                        0.66,
                    ),
                    ShaderStyle::WarmPulse,
                    ParticleStyle::Embers,
                    SoundProfile::SoftMatte,
                ),
                (
                    make_theme(
                        "Void Crimson",
                        [12, 8, 10],
                        [22, 13, 16],
                        [34, 19, 24],
                        [246, 234, 236],
                        [156, 126, 134],
                        [244, 72, 94],
                        [186, 62, 140],
                        [244, 66, 86],
                        [84, 46, 56],
                        8.0,
                        0.78,
                    ),
                    ShaderStyle::VoidPulse,
                    ParticleStyle::Sparks,
                    SoundProfile::Tactile,
                ),
                (
                    make_theme(
                        "Ultraviolet",
                        [10, 8, 18],
                        [18, 14, 30],
                        [28, 22, 46],
                        [240, 236, 255],
                        [142, 132, 178],
                        [168, 108, 255],
                        [88, 224, 255],
                        [160, 96, 255],
                        [68, 52, 108],
                        12.0,
                        0.85,
                    ),
                    ShaderStyle::PrismWave,
                    ParticleStyle::Orbs,
                    SoundProfile::Crisp,
                ),
                (
                    make_theme(
                        "Ember Forge",
                        [15, 10, 8],
                        [26, 17, 13],
                        [40, 25, 19],
                        [250, 238, 228],
                        [168, 138, 122],
                        [255, 122, 62],
                        [250, 194, 78],
                        [255, 106, 50],
                        [92, 58, 44],
                        9.0,
                        0.76,
                    ),
                    ShaderStyle::WarmPulse,
                    ParticleStyle::Sparks,
                    SoundProfile::Tactile,
                ),
                (
                    make_theme(
                        "Bioluminescent",
                        [6, 11, 15],
                        [10, 20, 26],
                        [16, 30, 40],
                        [224, 246, 250],
                        [116, 154, 168],
                        [64, 248, 222],
                        [72, 142, 255],
                        [48, 232, 210],
                        [36, 78, 92],
                        14.0,
                        0.82,
                    ),
                    ShaderStyle::LiquidMetal,
                    ParticleStyle::Orbs,
                    SoundProfile::Crisp,
                ),
                (
                    make_theme(
                        "Titanium",
                        [14, 15, 18],
                        [24, 26, 30],
                        [36, 38, 44],
                        [238, 240, 244],
                        [142, 146, 154],
                        [188, 202, 222],
                        [118, 134, 158],
                        [170, 186, 210],
                        [74, 80, 92],
                        6.0,
                        0.42,
                    ),
                    ShaderStyle::SignalLines,
                    ParticleStyle::Dust,
                    SoundProfile::Flat,
                ),
                (
                    make_theme(
                        "Arctic Mono",
                        [16, 18, 22],
                        [26, 30, 36],
                        [38, 44, 54],
                        [246, 248, 252],
                        [156, 164, 178],
                        [226, 238, 255],
                        [134, 186, 246],
                        [204, 224, 255],
                        [82, 92, 108],
                        10.0,
                        0.46,
                    ),
                    ShaderStyle::AuroraDrift,
                    ParticleStyle::Snow,
                    SoundProfile::Crisp,
                ),
                (
                    make_theme(
                        "Obsidian Gold",
                        [9, 9, 10],
                        [17, 16, 16],
                        [27, 25, 22],
                        [248, 244, 232],
                        [154, 144, 124],
                        [238, 198, 98],
                        [198, 156, 72],
                        [234, 186, 82],
                        [78, 68, 46],
                        11.0,
                        0.65,
                    ),
                    ShaderStyle::VoidPulse,
                    ParticleStyle::Dust,
                    SoundProfile::SoftMatte,
                ),
                (
                    make_theme(
                        "Nebula Glass",
                        [10, 9, 18],
                        [18, 17, 32],
                        [28, 26, 48],
                        [242, 240, 254],
                        [148, 142, 176],
                        [122, 214, 255],
                        [255, 118, 206],
                        [148, 154, 255],
                        [76, 68, 118],
                        16.0,
                        0.88,
                    ),
                    ShaderStyle::PrismWave,
                    ParticleStyle::Orbs,
                    SoundProfile::Crisp,
                ),
            ]
        })
        .as_slice()
}

pub fn find_preset_by_name(
    name: &str,
) -> Option<(ThemeConfig, ShaderStyle, ParticleStyle, SoundProfile)> {
    all_builtin_presets()
        .iter()
        .chain(all_unlockable_presets().iter())
        .find(|(p, _, _, _)| p.preset_name == name)
        .cloned()
}

pub fn apply_preset_bundle(
    theme: &mut ThemeConfig,
    effects: &mut EffectsConfig,
    audio_profile: &mut SoundProfile,
    preset: ThemeConfig,
    shader: ShaderStyle,
    particles: ParticleStyle,
    sound: SoundProfile,
) {
    *theme = preset;
    effects.shader_style = shader;
    effects.particle_style = particles;
    *audio_profile = sound;
}

pub fn install_fonts_with_selection(ctx: &egui::Context, font_id: &str) {
    let mut fonts = FontDefinitions::default();

    let selected = FONT_CATALOG
        .iter()
        .find(|f| f.id == font_id)
        .unwrap_or(&FONT_CATALOG[0]);

    let mut loaded_sans = false;
    for path in selected.regular_paths.iter().chain(&[
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]) {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("ui_sans".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "ui_sans".to_owned());
            loaded_sans = true;
            break;
        }
    }

    let windir = std::env::var("WINDIR")
        .or_else(|_| std::env::var("SystemRoot"))
        .unwrap_or_else(|_| r"C:\Windows".to_string());
    let fdir = std::path::PathBuf::from(windir).join("Fonts");
    let mut loaded_semi = false;
    for path in selected.bold_paths.iter().chain(&[
        r"C:\Windows\Fonts\seguisb.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\bahnschrift.ttf",
    ]) {
        let p = std::path::Path::new(path)
            .file_name()
            .map(|f| fdir.join(f))
            .filter(|f| f.is_file())
            .unwrap_or_else(|| std::path::PathBuf::from(path));
        if let Ok(bytes) = std::fs::read(&p) {
            fonts
                .font_data
                .insert("ui_semi".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Name("semibold".into()))
                .or_default()
                .push("ui_semi".to_owned());
            if loaded_sans {
                fonts
                    .families
                    .entry(FontFamily::Name("semibold".into()))
                    .or_default()
                    .push("ui_sans".to_owned());
            }
            loaded_semi = true;
            break;
        }
    }
    // Always register "semibold" so widgets never panic or draw blank if no bold font file exists
    if !loaded_semi {
        let fallback = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .insert(FontFamily::Name("semibold".into()), fallback);
    }

    let candidates_mono = ["CascadiaMono.ttf", "CascadiaCode.ttf", "consola.ttf"];
    for name in candidates_mono {
        if let Ok(bytes) = std::fs::read(fdir.join(name)) {
            fonts
                .font_data
                .insert("ui_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "ui_mono".to_owned());
            break;
        }
    }

    // Optional CJK fallback font so Japanese/Chinese/Korean game titles render cleanly
    for cjk in ["meiryo.ttc", "msyh.ttc", "malgun.ttf"] {
        let p = fdir.join(cjk);
        if p.is_file()
            && let Ok(bytes) = std::fs::read(&p)
        {
            fonts
                .font_data
                .insert("ui_cjk".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("ui_cjk".to_owned());
            fonts
                .families
                .entry(FontFamily::Name("semibold".into()))
                .or_default()
                .push("ui_cjk".to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);
}

pub fn apply_theme_to_ctx(ctx: &egui::Context, theme: &ThemeConfig) {
    let mut visuals = Visuals::dark();
    let surface_fill = rgba(theme.surface, theme.surface_opacity);
    let elevated = rgb(theme.surface_elevated);
    let accent = rgb(theme.accent);
    let border_col = rgba(theme.border, theme.border_opacity);
    let radius = theme.card_radius.clamp(2.0, 22.0);
    let widget_radius = (radius * 0.65).clamp(4.0, 14.0);

    visuals.override_text_color = Some(rgb(theme.text));
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = rgba(theme.surface, (theme.surface_opacity + 0.08).min(0.98));
    visuals.window_stroke = Stroke::new(1.0, border_col);
    visuals.window_corner_radius = egui::CornerRadius::same(radius.round() as u8);
    visuals.faint_bg_color = rgba(theme.surface_elevated, 0.55);
    visuals.extreme_bg_color = rgba(theme.bg, 0.85);
    visuals.selection.bg_fill = rgba(theme.accent, 0.28);
    visuals.selection.stroke = Stroke::new(1.0, accent);
    visuals.hyperlink_color = accent;

    visuals.widgets.noninteractive.bg_fill = surface_fill;
    visuals.widgets.noninteractive.weak_bg_fill = rgba(theme.surface, 0.5);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border_col);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, rgb(theme.text));
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(widget_radius as u8);

    visuals.widgets.inactive.bg_fill = rgba(theme.surface_elevated, 0.82);
    visuals.widgets.inactive.weak_bg_fill = rgba(theme.surface_elevated, 0.55);
    visuals.widgets.inactive.bg_stroke =
        Stroke::new(1.0, rgba(theme.border, theme.border_opacity * 0.75));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, rgb(theme.text));
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(widget_radius as u8);

    visuals.widgets.hovered.bg_fill =
        rgba(mix_rgb(theme.surface_elevated, theme.accent, 0.16), 0.96);
    visuals.widgets.hovered.weak_bg_fill =
        rgba(mix_rgb(theme.surface_elevated, theme.accent, 0.12), 0.85);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, rgba(theme.accent, 0.75));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, rgb(theme.text));
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(widget_radius as u8);

    visuals.widgets.active.bg_fill = rgba(mix_rgb(theme.surface_elevated, theme.accent, 0.28), 1.0);
    visuals.widgets.active.weak_bg_fill = rgba(theme.accent, 0.35);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2, accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, rgb(theme.text));
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(widget_radius as u8);

    visuals.widgets.open.bg_fill = elevated;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, accent);
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(widget_radius as u8);

    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(150),
    };
    visuals.window_shadow = visuals.popup_shadow;

    ctx.set_visuals(visuals);
    ctx.set_zoom_factor(theme.ui_scale.clamp(0.85, 1.3));

    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.bar_outer_margin = 3.0;
    style.animation_time = 0.16;
    ctx.set_global_style(style);
}
