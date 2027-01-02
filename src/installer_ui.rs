//! Shared visual language for the OLauncher installer and uninstaller windows.
//! Mirrors OLauncher's Obsidian theme so setup feels like part of the app.

#![allow(dead_code)]

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Pos2, Rect, Response,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(10, 11, 14);
pub const SURFACE: Color32 = Color32::from_rgb(17, 19, 24);
pub const SURFACE_ELEVATED: Color32 = Color32::from_rgb(25, 28, 36);
pub const FIELD_BG: Color32 = Color32::from_rgb(11, 13, 18);
pub const TEXT: Color32 = Color32::from_rgb(236, 240, 246);
pub const MUTED: Color32 = Color32::from_rgb(132, 141, 158);
pub const FAINT: Color32 = Color32::from_rgb(92, 101, 119);
pub const ACCENT: Color32 = Color32::from_rgb(108, 224, 255);
pub const WARM: Color32 = Color32::from_rgb(229, 174, 124);
pub const BORDER: Color32 = Color32::from_rgb(46, 53, 69);
pub const SUCCESS: Color32 = Color32::from_rgb(110, 226, 160);
pub const DANGER: Color32 = Color32::from_rgb(255, 118, 118);

pub fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let k = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * k).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * k).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * k).round() as u8,
    )
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var("WINDIR")
        .or_else(|_| std::env::var("SystemRoot"))
        .unwrap_or_else(|_| r"C:\Windows".to_string());
    let fdir = std::path::PathBuf::from(windir).join("Fonts");

    let sans = ["segoeui.ttf", "SegUIVar.ttf", "arial.ttf"];
    for name in sans {
        if let Ok(bytes) = std::fs::read(fdir.join(name)) {
            fonts.font_data.insert(
                "ui_sans".to_owned(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "ui_sans".to_owned());
            break;
        }
    }

    let mut has_semibold = false;
    for name in ["seguisb.ttf", "segoeuib.ttf", "bahnschrift.ttf"] {
        if let Ok(bytes) = std::fs::read(fdir.join(name)) {
            fonts.font_data.insert(
                "ui_semi".to_owned(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            let fallback = fonts
                .families
                .get(&FontFamily::Proportional)
                .cloned()
                .unwrap_or_default();
            let mut family = vec!["ui_semi".to_owned()];
            family.extend(fallback);
            fonts
                .families
                .insert(FontFamily::Name("semibold".into()), family);
            has_semibold = true;
            break;
        }
    }
    if !has_semibold {
        let fallback = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .insert(FontFamily::Name("semibold".into()), fallback);
    }

    ctx.set_fonts(fonts);
}

pub fn apply_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = BG;
    visuals.window_fill = BG;
    visuals.window_stroke = Stroke::NONE;
    visuals.extreme_bg_color = FIELD_BG;
    visuals.faint_bg_color = SURFACE_ELEVATED;
    visuals.selection.bg_fill = with_alpha(ACCENT, 0.30);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.text_cursor.stroke = Stroke::new(1.5, ACCENT);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.interact_size = Vec2::new(40.0, 34.0);
    style.animation_time = 0.14;
    ctx.set_global_style(style);
}

pub fn install_icon(ctx: &egui::Context) -> egui::TextureHandle {
    const PNG: &[u8] = include_bytes!("../assets/olauncher_256.png");
    match image::load_from_memory(PNG) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let color =
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
            ctx.load_texture("olauncher_setup_icon", color, egui::TextureOptions::LINEAR)
        }
        Err(_) => ctx.load_texture(
            "olauncher_setup_icon",
            egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
            egui::TextureOptions::LINEAR,
        ),
    }
}

pub fn app_icon() -> egui::IconData {
    const PNG: &[u8] = include_bytes!("../assets/olauncher_64.png");
    match image::load_from_memory(PNG) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width: w,
                height: h,
            }
        }
        Err(_) => egui::IconData {
            rgba: vec![0u8; 4],
            width: 1,
            height: 1,
        },
    }
}

fn radial_glow(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32, alpha: f32) {
    // A triangle fan with a colored center and transparent rim interpolates smoothly, so
    // the ambient glow stays soft instead of showing the steps of stacked circles.
    if radius <= 0.0 || alpha <= 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, with_alpha(color, alpha));
    const SEGMENTS: usize = 72;
    for i in 0..SEGMENTS {
        let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let offset = Vec2::new(angle.cos(), angle.sin()) * radius;
        mesh.colored_vertex(center + offset, with_alpha(color, 0.0));
    }
    for i in 0..SEGMENTS {
        let next = (i + 1) % SEGMENTS;
        mesh.add_triangle(0, 1 + i as u32, 1 + next as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
}

pub fn paint_background(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, BG);

    // Soft branded glows: cool cyan top-right, warm amber bottom-left.
    radial_glow(
        painter,
        Pos2::new(rect.right() - 40.0, rect.top() + 16.0),
        540.0,
        ACCENT,
        0.095,
    );
    radial_glow(
        painter,
        Pos2::new(rect.right() - 130.0, rect.top() + 70.0),
        250.0,
        ACCENT,
        0.050,
    );
    radial_glow(
        painter,
        Pos2::new(rect.left() + 24.0, rect.bottom() - 16.0),
        460.0,
        WARM,
        0.060,
    );
    radial_glow(
        painter,
        Pos2::new(rect.left() + 110.0, rect.bottom() - 60.0),
        210.0,
        WARM,
        0.030,
    );

    // Thin accent hairline along the top edge.
    let line = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + 2.0));
    painter.rect_filled(line, 0.0, with_alpha(ACCENT, 0.34));
}

pub fn paint_icon(painter: &egui::Painter, texture: &egui::TextureHandle, rect: Rect) {
    // Framed tile behind the logo gives it a crisp edge on dark backgrounds.
    painter.rect_filled(rect, CornerRadius::same(14), SURFACE_ELEVATED);
    painter.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0, with_alpha(BORDER, 0.9)),
        StrokeKind::Inside,
    );
    let inset = rect.shrink(3.0);
    painter.image(
        texture.id(),
        inset,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

pub fn card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    // Frame sizes itself to its contents, so pin the inner width to the full row;
    // otherwise cards with only wrapped text shrink and break the vertical alignment.
    let inner_width = (ui.available_width() - 32.0).max(0.0);
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, with_alpha(BORDER, 0.9)))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_width(inner_width);
            add_contents(ui);
        });
}

pub fn section_label(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(body(12.0)).color(MUTED));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

pub fn button(ui: &mut Ui, label: &str, kind: ButtonKind, enabled: bool) -> Response {
    button_sized(ui, label, kind, enabled, 0.0)
}

pub fn button_sized(
    ui: &mut Ui,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    min_width: f32,
) -> Response {
    let font = semibold(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), TEXT);
    let width = (galley.size().x + 36.0).max(92.0).max(min_width);
    let height = 38.0;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();

    let (bg, border, text_color) = match kind {
        ButtonKind::Primary => {
            if !enabled {
                (
                    with_alpha(ACCENT, 0.16),
                    with_alpha(ACCENT, 0.22),
                    with_alpha(TEXT, 0.38),
                )
            } else if pressed {
                (mix(ACCENT, BG, 0.22), ACCENT, BG)
            } else if hovered {
                (
                    mix(ACCENT, Color32::WHITE, 0.18),
                    mix(ACCENT, Color32::WHITE, 0.35),
                    BG,
                )
            } else {
                (ACCENT, ACCENT, BG)
            }
        }
        ButtonKind::Secondary => {
            if !enabled {
                (
                    with_alpha(SURFACE_ELEVATED, 0.45),
                    with_alpha(BORDER, 0.5),
                    FAINT,
                )
            } else if pressed {
                (
                    mix(SURFACE_ELEVATED, ACCENT, 0.18),
                    with_alpha(ACCENT, 0.65),
                    TEXT,
                )
            } else if hovered {
                (
                    mix(SURFACE_ELEVATED, ACCENT, 0.10),
                    with_alpha(ACCENT, 0.55),
                    TEXT,
                )
            } else {
                (SURFACE_ELEVATED, BORDER, TEXT)
            }
        }
        ButtonKind::Ghost => {
            if !enabled {
                (Color32::TRANSPARENT, Color32::TRANSPARENT, FAINT)
            } else if pressed {
                (
                    with_alpha(SURFACE_ELEVATED, 0.9),
                    Color32::TRANSPARENT,
                    TEXT,
                )
            } else if hovered {
                (
                    with_alpha(SURFACE_ELEVATED, 0.72),
                    Color32::TRANSPARENT,
                    TEXT,
                )
            } else {
                (Color32::TRANSPARENT, Color32::TRANSPARENT, MUTED)
            }
        }
        ButtonKind::Danger => {
            if !enabled {
                (
                    with_alpha(DANGER, 0.08),
                    with_alpha(DANGER, 0.2),
                    with_alpha(DANGER, 0.45),
                )
            } else if pressed {
                (with_alpha(DANGER, 0.34), with_alpha(DANGER, 0.85), TEXT)
            } else if hovered {
                (
                    with_alpha(DANGER, 0.24),
                    with_alpha(DANGER, 0.75),
                    mix(DANGER, Color32::WHITE, 0.25),
                )
            } else {
                (with_alpha(DANGER, 0.10), with_alpha(DANGER, 0.42), DANGER)
            }
        }
    };

    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(10),
        bg,
        if border == Color32::TRANSPARENT {
            Stroke::NONE
        } else {
            Stroke::new(1.0, border)
        },
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        text_color,
    );

    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

/// Custom checkbox row with title + muted description. Clicking anywhere toggles it.
pub fn checkbox_row(
    ui: &mut Ui,
    checked: &mut bool,
    title: &str,
    description: &str,
    enabled: bool,
) -> Response {
    let height = if description.is_empty() { 40.0 } else { 52.0 };
    let width = ui.available_width();
    let (rect, mut response) = ui.allocate_exact_size(
        Vec2::new(width, height),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    if enabled {
        if response.clicked() {
            *checked = !*checked;
        }
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(
            rect,
            CornerRadius::same(9),
            with_alpha(SURFACE_ELEVATED, 0.55),
        );
    }

    let box_size = 18.0;
    let box_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.center().y - box_size * 0.5),
        Vec2::splat(box_size),
    );
    let (box_bg, box_stroke) = if !enabled {
        (with_alpha(FIELD_BG, 0.6), with_alpha(BORDER, 0.6))
    } else if *checked {
        (with_alpha(ACCENT, 0.92), ACCENT)
    } else if hovered {
        (FIELD_BG, with_alpha(ACCENT, 0.6))
    } else {
        (FIELD_BG, BORDER)
    };
    painter.rect(
        box_rect,
        CornerRadius::same(5),
        box_bg,
        Stroke::new(1.0, box_stroke),
        StrokeKind::Inside,
    );
    if *checked {
        let c = box_rect.center();
        let pts = vec![
            c + Vec2::new(-4.4, 0.2),
            c + Vec2::new(-1.4, 3.4),
            c + Vec2::new(4.6, -3.4),
        ];
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(2.0, Color32::from_rgb(8, 16, 22)),
        ));
    }

    let text_left = rect.left() + 38.0;
    let title_color = if enabled { TEXT } else { FAINT };
    if description.is_empty() {
        painter.text(
            Pos2::new(text_left, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            semibold(13.0),
            title_color,
        );
    } else {
        painter.text(
            Pos2::new(text_left, rect.center().y - 8.0),
            Align2::LEFT_CENTER,
            title,
            semibold(13.0),
            title_color,
        );
        painter.text(
            Pos2::new(text_left, rect.center().y + 9.0),
            Align2::LEFT_CENTER,
            description,
            body(11.5),
            if enabled { MUTED } else { FAINT },
        );
    }

    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *checked, title));
    response
}

pub fn progress_bar(ui: &mut Ui, fraction: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let radius = CornerRadius::same((height * 0.5).round().max(1.0) as u8);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, with_alpha(SURFACE_ELEVATED, 0.95));
    let clamped = fraction.clamp(0.0, 1.0);
    if clamped > 0.0 {
        let width = (rect.width() * clamped).max(height);
        let fill = Rect::from_min_size(rect.min, Vec2::new(width.min(rect.width()), height));
        painter.rect_filled(fill, radius, ACCENT);
    }
}

pub fn paint_check_badge(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    painter.circle_filled(center, radius, with_alpha(color, 0.14));
    painter.circle_stroke(center, radius, Stroke::new(1.5, with_alpha(color, 0.65)));
    let pts = vec![
        center + Vec2::new(-radius * 0.38, radius * 0.02),
        center + Vec2::new(-radius * 0.10, radius * 0.30),
        center + Vec2::new(radius * 0.42, radius * -0.28),
    ];
    painter.add(egui::Shape::line(pts, Stroke::new(2.4, color)));
}

pub fn paint_bullet(
    painter: &egui::Painter,
    origin: Pos2,
    text: &str,
    color: Color32,
    font: FontId,
) -> f32 {
    painter.circle_filled(origin + Vec2::new(4.0, 0.0), 2.2, with_alpha(color, 0.8));
    let galley = painter.layout_no_wrap(text.to_string(), font, color);
    let h = galley.size().y;
    painter.galley(origin + Vec2::new(16.0, -h * 0.5), galley, color);
    h
}

/// Simple key/value row used on summary cards with clipping to avoid overlapping long paths.
pub fn kv_row(ui: &mut Ui, label: &str, value: &str, value_color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
    let painter = ui.painter();
    let label_galley = painter.layout_no_wrap(label.to_string(), body(12.0), MUTED);
    let label_w = label_galley.size().x;
    painter.galley(
        Pos2::new(rect.left() + 2.0, rect.center().y - label_galley.size().y * 0.5),
        label_galley,
        MUTED,
    );
    let max_val_w = (rect.width() - label_w - 18.0).max(40.0);
    let clip = Rect::from_min_max(
        Pos2::new(rect.right() - max_val_w - 2.0, rect.top()),
        Pos2::new(rect.right() - 2.0, rect.bottom()),
    );
    let val_galley = painter.layout_no_wrap(value.to_string(), semibold(12.5), value_color);
    let vx = if val_galley.size().x <= max_val_w {
        clip.right() - val_galley.size().x
    } else {
        clip.left()
    };
    painter.with_clip_rect(clip).galley(
        Pos2::new(vx, rect.center().y - val_galley.size().y * 0.5),
        val_galley,
        value_color,
    );
}
