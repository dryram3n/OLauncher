use crate::artwork::ArtManager;
use crate::models::{GameEntry, ThemeConfig};
use crate::theme::{mix_rgb, rgb, rgba};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Response, Sense, Shape,
    Stroke, Ui, Vec2,
};

pub fn semi_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn body_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn mono_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

#[derive(Clone, Copy)]
pub enum IconKind {
    Play,
    Star(bool),
    Pin(bool),
    Search,
    Refresh,
    Plus,
    Expand,
    Folder,
    Close,
    Grid,
    List,
    Gamepad,
    Sparkles,
    Drive,
    Eye,
    EyeOff,
    Volume(bool),
    Palette,
    Cursor,
    Layers,
    Database,
    Gear,
}

pub fn paint_icon(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    kind: IconKind,
    color: Color32,
) {
    let r = size * 0.5;
    let stroke = Stroke::new((size * 0.11).max(1.2), color);

    match kind {
        IconKind::Play => {
            let pts = vec![
                center + Vec2::new(-r * 0.55, -r * 0.72),
                center + Vec2::new(-r * 0.55, r * 0.72),
                center + Vec2::new(r * 0.72, 0.0),
            ];
            painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::Star(filled) => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let rad = if i % 2 == 0 { r * 0.92 } else { r * 0.42 };
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                pts.push(center + Vec2::new(a.cos(), a.sin()) * rad);
            }
            if filled {
                painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
            } else {
                painter.add(Shape::closed_line(pts, stroke));
            }
        }
        IconKind::Pin(filled) => {
            let pts = vec![
                center + Vec2::new(-r * 0.45, -r * 0.75),
                center + Vec2::new(r * 0.45, -r * 0.75),
                center + Vec2::new(r * 0.35, -r * 0.08),
                center + Vec2::new(r * 0.65, r * 0.2),
                center + Vec2::new(-r * 0.65, r * 0.2),
                center + Vec2::new(-r * 0.35, -r * 0.08),
            ];
            if filled {
                painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
            } else {
                painter.add(Shape::closed_line(pts, stroke));
            }
            painter.line_segment(
                [
                    center + Vec2::new(0.0, r * 0.2),
                    center + Vec2::new(0.0, r * 0.85),
                ],
                stroke,
            );
        }
        IconKind::Search => {
            let c = center + Vec2::new(-r * 0.16, -r * 0.16);
            painter.circle_stroke(c, r * 0.56, stroke);
            painter.line_segment(
                [
                    c + Vec2::new(r * 0.4, r * 0.4),
                    center + Vec2::new(r * 0.78, r * 0.78),
                ],
                stroke,
            );
        }
        IconKind::Refresh => {
            let steps = 16;
            let mut pts = Vec::with_capacity(steps);
            for i in 0..steps {
                let t = i as f32 / (steps - 1) as f32;
                let a = -0.35 + t * 5.0;
                pts.push(center + Vec2::new(a.cos(), a.sin()) * r * 0.68);
            }
            painter.add(Shape::line(pts, stroke));
            let tip = center + Vec2::new((-0.35f32).cos(), (-0.35f32).sin()) * r * 0.68;
            painter.line_segment([tip, tip + Vec2::new(-r * 0.38, -r * 0.06)], stroke);
            painter.line_segment([tip, tip + Vec2::new(r * 0.02, -r * 0.38)], stroke);
        }
        IconKind::Plus => {
            painter.line_segment(
                [
                    center + Vec2::new(-r * 0.7, 0.0),
                    center + Vec2::new(r * 0.7, 0.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(0.0, -r * 0.7),
                    center + Vec2::new(0.0, r * 0.7),
                ],
                stroke,
            );
        }
        IconKind::Close => {
            painter.line_segment(
                [
                    center + Vec2::new(-r * 0.58, -r * 0.58),
                    center + Vec2::new(r * 0.58, r * 0.58),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(r * 0.58, -r * 0.58),
                    center + Vec2::new(-r * 0.58, r * 0.58),
                ],
                stroke,
            );
        }
        IconKind::Expand => {
            let d = r * 0.7;
            let k = r * 0.35;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = center + Vec2::new(sx * d, sy * d);
                painter.line_segment([corner, corner + Vec2::new(-sx * k, 0.0)], stroke);
                painter.line_segment([corner, corner + Vec2::new(0.0, -sy * k)], stroke);
            }
        }
        IconKind::Folder => {
            let rect = Rect::from_center_size(
                center + Vec2::new(0.0, r * 0.1),
                Vec2::new(r * 1.6, r * 1.1),
            );
            painter.rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(rect.left(), rect.top() - r * 0.2),
                    Pos2::new(rect.left() + r * 0.65, rect.top() - r * 0.2),
                ],
                stroke,
            );
        }
        IconKind::Grid => {
            let s = r * 0.62;
            let gap = r * 0.18;
            for ox in [-gap - s * 0.5, gap + s * 0.5] {
                for oy in [-gap - s * 0.5, gap + s * 0.5] {
                    painter.rect_stroke(
                        Rect::from_center_size(center + Vec2::new(ox, oy), Vec2::splat(s)),
                        1.5,
                        stroke,
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
        IconKind::List => {
            for oy in [-r * 0.52, 0.0, r * 0.52] {
                painter.circle_filled(center + Vec2::new(-r * 0.68, oy), r * 0.12, color);
                painter.line_segment(
                    [
                        center + Vec2::new(-r * 0.35, oy),
                        center + Vec2::new(r * 0.78, oy),
                    ],
                    stroke,
                );
            }
        }
        IconKind::Gamepad => {
            let body = Rect::from_center_size(center, Vec2::new(r * 1.75, r * 1.05));
            painter.rect_stroke(body, r * 0.45, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    center + Vec2::new(-r * 0.5, 0.0),
                    center + Vec2::new(-r * 0.2, 0.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(-r * 0.35, -r * 0.16),
                    center + Vec2::new(-r * 0.35, r * 0.16),
                ],
                stroke,
            );
            painter.circle_filled(center + Vec2::new(r * 0.35, -r * 0.12), r * 0.11, color);
            painter.circle_filled(center + Vec2::new(r * 0.52, r * 0.12), r * 0.11, color);
        }
        IconKind::Sparkles => {
            let pts = vec![
                center + Vec2::new(0.0, -r * 0.85),
                center + Vec2::new(r * 0.22, -r * 0.22),
                center + Vec2::new(r * 0.85, 0.0),
                center + Vec2::new(r * 0.22, r * 0.22),
                center + Vec2::new(0.0, r * 0.85),
                center + Vec2::new(-r * 0.22, r * 0.22),
                center + Vec2::new(-r * 0.85, 0.0),
                center + Vec2::new(-r * 0.22, -r * 0.22),
            ];
            painter.add(Shape::closed_line(pts, stroke));
        }
        IconKind::Drive => {
            let rect = Rect::from_center_size(center, Vec2::new(r * 1.5, r * 1.0));
            painter.rect_stroke(rect, 2.5, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(rect.left(), center.y + r * 0.14),
                    Pos2::new(rect.right(), center.y + r * 0.14),
                ],
                stroke,
            );
            painter.circle_filled(
                Pos2::new(rect.right() - r * 0.28, center.y + r * 0.32),
                r * 0.1,
                color,
            );
        }
        IconKind::Eye | IconKind::EyeOff => {
            let w = r * 0.85;
            let h = r * 0.48;
            let pts: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = (i as f32 / 12.0) * std::f32::consts::TAU;
                    center + Vec2::new(a.cos() * w, a.sin() * h)
                })
                .collect();
            painter.add(Shape::line(pts, stroke));
            painter.circle_filled(center, r * 0.2, color);
            if matches!(kind, IconKind::EyeOff) {
                painter.line_segment(
                    [
                        center + Vec2::new(-r * 0.72, -r * 0.65),
                        center + Vec2::new(r * 0.72, r * 0.65),
                    ],
                    stroke,
                );
            }
        }
        IconKind::Volume(on) => {
            let pts = vec![
                center + Vec2::new(-r * 0.65, -r * 0.28),
                center + Vec2::new(-r * 0.25, -r * 0.28),
                center + Vec2::new(r * 0.15, -r * 0.66),
                center + Vec2::new(r * 0.15, r * 0.66),
                center + Vec2::new(-r * 0.25, r * 0.28),
                center + Vec2::new(-r * 0.65, r * 0.28),
            ];
            painter.add(Shape::closed_line(pts, stroke));
            if on {
                painter.line_segment(
                    [
                        center + Vec2::new(r * 0.45, -r * 0.35),
                        center + Vec2::new(r * 0.45, r * 0.35),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        center + Vec2::new(r * 0.72, -r * 0.55),
                        center + Vec2::new(r * 0.72, r * 0.55),
                    ],
                    stroke,
                );
            } else {
                painter.line_segment(
                    [
                        center + Vec2::new(r * 0.38, -r * 0.32),
                        center + Vec2::new(r * 0.78, r * 0.32),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        center + Vec2::new(r * 0.78, -r * 0.32),
                        center + Vec2::new(r * 0.38, r * 0.32),
                    ],
                    stroke,
                );
            }
        }
        IconKind::Palette => {
            painter.circle_stroke(center, r * 0.78, stroke);
            painter.circle_filled(center + Vec2::new(-r * 0.3, -r * 0.22), r * 0.13, color);
            painter.circle_filled(center + Vec2::new(r * 0.18, -r * 0.34), r * 0.13, color);
            painter.circle_filled(center + Vec2::new(r * 0.35, r * 0.12), r * 0.13, color);
        }
        IconKind::Cursor => {
            let pts = vec![
                center + Vec2::new(-r * 0.5, -r * 0.75),
                center + Vec2::new(-r * 0.5, r * 0.65),
                center + Vec2::new(-r * 0.05, r * 0.25),
                center + Vec2::new(r * 0.55, r * 0.22),
            ];
            painter.add(Shape::closed_line(pts, stroke));
        }
        IconKind::Layers => {
            for dy in [-r * 0.35, 0.0, r * 0.35] {
                let pts = vec![
                    center + Vec2::new(0.0, dy - r * 0.28),
                    center + Vec2::new(r * 0.78, dy),
                    center + Vec2::new(0.0, dy + r * 0.28),
                    center + Vec2::new(-r * 0.78, dy),
                ];
                painter.add(Shape::closed_line(pts, stroke));
            }
        }
        IconKind::Database => {
            let rect = Rect::from_center_size(center, Vec2::new(r * 1.4, r * 1.45));
            painter.rect_stroke(rect, r * 0.28, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(rect.left(), center.y - r * 0.22),
                    Pos2::new(rect.right(), center.y - r * 0.22),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(rect.left(), center.y + r * 0.22),
                    Pos2::new(rect.right(), center.y + r * 0.22),
                ],
                stroke,
            );
        }
        IconKind::Gear => {
            let teeth = 8;
            let outer = r * 0.88;
            let inner = r * 0.64;
            let mut pts = Vec::with_capacity(teeth * 4);
            for i in 0..teeth {
                let base = (i as f32 / teeth as f32) * std::f32::consts::TAU;
                let step = std::f32::consts::TAU / teeth as f32;
                let a0 = base - step * 0.20;
                let a1 = base - step * 0.12;
                let a2 = base + step * 0.12;
                let a3 = base + step * 0.20;
                pts.push(center + Vec2::new(a0.cos() * inner, a0.sin() * inner));
                pts.push(center + Vec2::new(a1.cos() * outer, a1.sin() * outer));
                pts.push(center + Vec2::new(a2.cos() * outer, a2.sin() * outer));
                pts.push(center + Vec2::new(a3.cos() * inner, a3.sin() * inner));
            }
            painter.add(Shape::closed_line(pts, stroke));
            painter.circle_stroke(center, r * 0.30, stroke);
        }
    }
}

pub fn icon_button(
    ui: &mut Ui,
    icon: IconKind,
    tooltip: &str,
    size: f32,
    active: bool,
    theme: &ThemeConfig,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let bg = if active {
        rgba(theme.accent, 0.22)
    } else if resp.hovered() {
        rgba(theme.surface_elevated, 0.95)
    } else {
        rgba(theme.surface, 0.55)
    };
    let stroke_col = if active || resp.hovered() {
        rgba(theme.accent, if active { 0.8 } else { 0.45 })
    } else {
        rgba(theme.border, theme.border_opacity * 0.55)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        bg,
        Stroke::new(1.0, stroke_col),
        egui::StrokeKind::Inside,
    );
    let fg = if active {
        rgb(theme.accent)
    } else if resp.hovered() {
        rgb(theme.text)
    } else {
        rgb(theme.text_muted)
    };
    paint_icon(ui.painter(), rect.center(), size * 0.5, icon, fg);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let label = tooltip.to_string();
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            if label.is_empty() { "Button" } else { &label },
        )
    });
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

pub fn pill_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    theme: &ThemeConfig,
    accent_override: Option<[u8; 3]>,
) -> Response {
    let acc = accent_override.unwrap_or(theme.accent);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), semi_font(12.0), rgb(theme.text));
    let desired = Vec2::new(galley.size().x + 20.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if active {
        rgba(acc, 0.22)
    } else if resp.hovered() {
        rgba(theme.surface_elevated, 0.95)
    } else {
        rgba(theme.surface, 0.55)
    };
    let border = if active {
        rgba(acc, 0.78)
    } else if resp.hovered() {
        rgba(theme.border, 0.85)
    } else {
        rgba(theme.border, theme.border_opacity * 0.5)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(13),
        bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let text_col = if active {
        rgb(mix_rgb(acc, theme.text, 0.45))
    } else if resp.hovered() {
        rgb(theme.text)
    } else {
        rgb(theme.text_muted)
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        semi_font(12.0),
        text_col,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    resp
}

pub fn draw_cover_art(
    painter: &egui::Painter,
    rect: Rect,
    game: &GameEntry,
    art: &mut ArtManager,
    radius: f32,
    theme: &ThemeConfig,
) {
    let cr = CornerRadius::same(radius.round().clamp(2.0, 22.0) as u8);
    if let Some((tex, _)) = art.get_cover(game) {
        let tex_sz = tex.resolution_vec2();
        let is_square_icon = (tex_sz.x / tex_sz.y.max(1.0) - 1.0).abs() < 0.22
            && tex_sz.x <= 256.0
            && game.cover_path.is_none();

        if is_square_icon {
            // Paint sleek obsidian gradient tile with crisp centered icon
            paint_procedural_cover_bg(painter, rect, game, cr, theme);
            let icon_sz = (rect.width() * 0.44).min(78.0);
            let icon_rect = Rect::from_center_size(
                rect.center() - Vec2::new(0.0, rect.height() * 0.08),
                Vec2::splat(icon_sz),
            );
            painter.image(
                tex.id(),
                icon_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            // Cover-fit crop so portrait artwork fills card cleanly without distortion
            let rect_aspect = rect.width() / rect.height().max(1.0);
            let tex_aspect = tex_sz.x / tex_sz.y.max(1.0);
            let uv = if tex_aspect > rect_aspect {
                let vis = rect_aspect / tex_aspect;
                let pad = (1.0 - vis) * 0.5;
                Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
            } else {
                let vis = tex_aspect / rect_aspect;
                let pad = (1.0 - vis) * 0.5;
                Rect::from_min_max(Pos2::new(0.0, pad), Pos2::new(1.0, 1.0 - pad))
            };
            painter.add(egui::Shape::Rect(egui::epaint::RectShape {
                rect,
                corner_radius: cr,
                fill: Color32::WHITE,
                stroke: Stroke::NONE,
                stroke_kind: egui::StrokeKind::Inside,
                round_to_pixels: None,
                blur_width: 0.0,
                angle: 0.0,
                brush: Some(std::sync::Arc::new(egui::epaint::Brush {
                    fill_texture_id: tex.id(),
                    uv,
                })),
            }));
        }
    } else {
        paint_procedural_cover_bg(painter, rect, game, cr, theme);
        let initials: String = game
            .title
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let display = if initials.is_empty() { "?" } else { &initials };
        painter.text(
            rect.center() - Vec2::new(0.0, rect.height() * 0.08),
            Align2::CENTER_CENTER,
            display,
            semi_font((rect.width() * 0.28).clamp(24.0, 56.0)),
            rgba(theme.text, 0.72),
        );
    }
}

fn paint_procedural_cover_bg(
    painter: &egui::Painter,
    rect: Rect,
    game: &GameEntry,
    cr: CornerRadius,
    theme: &ThemeConfig,
) {
    let (top, _bot) = crate::artwork::deterministic_card_gradient(&game.title, game.source);
    painter.rect_filled(rect, cr, rgb(theme.surface_elevated));
    let glow_center = Pos2::new(rect.center().x, rect.top() + rect.height() * 0.34);
    painter.circle_filled(
        glow_center,
        rect.width() * 0.65,
        Color32::from_rgba_unmultiplied(top.r(), top.g(), top.b(), 95),
    );
    painter.circle_filled(
        glow_center,
        rect.width() * 0.35,
        Color32::from_rgba_unmultiplied(top.r(), top.g(), top.b(), 70),
    );
    // Diagonal subtle geometric accent line
    painter.line_segment(
        [
            Pos2::new(rect.left() + 8.0, rect.top() + rect.height() * 0.62),
            Pos2::new(rect.right() - 8.0, rect.top() + rect.height() * 0.16),
        ],
        Stroke::new(1.0, rgba(game.source.badge_rgb(), 0.18)),
    );
}

#[derive(Default)]
pub struct CardInteraction {
    pub clicked: bool,
    pub play_clicked: bool,
    pub fav_clicked: bool,
    pub info_clicked: bool,
    pub cleanup_clicked: bool,
    pub hovered: bool,
    pub open_folder: bool,
    pub open_detail: bool,
    pub fetch_art: bool,
    pub toggle_hide: bool,
    pub toggle_pin: bool,
}

fn attach_game_context_menu(resp: &Response, game: &GameEntry, out: &mut CardInteraction) {
    resp.context_menu(|ui| {
        if ui.button("Launch Game").clicked() {
            out.play_clicked = true;
            ui.close();
        }
        if ui.button("Game Info (?)").clicked() {
            out.info_clicked = true;
            ui.close();
        }
        if ui.button("View Details").clicked() {
            out.open_detail = true;
            ui.close();
        }
        if ui
            .button(if game.favorite {
                "Remove Favorite"
            } else {
                "Add to Favorites"
            })
            .clicked()
        {
            out.fav_clicked = true;
            ui.close();
        }
        if ui
            .button(if game.pinned { "Unpin" } else { "Pin to Top" })
            .clicked()
        {
            out.toggle_pin = true;
            ui.close();
        }
        if ui.button("Fetch Artwork").clicked() {
            out.fetch_art = true;
            ui.close();
        }
        if ui.button("Open Install Folder").clicked() {
            out.open_folder = true;
            ui.close();
        }
        ui.separator();
        if ui
            .button(if game.hidden {
                "Unhide Game"
            } else {
                "Hide from Library"
            })
            .clicked()
        {
            out.toggle_hide = true;
            ui.close();
        }
        if ui
            .button(egui::RichText::new("Uninstall & Clean...").color(rgb([246, 138, 138])))
            .clicked()
        {
            out.cleanup_clicked = true;
            ui.close();
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn render_game_card(
    ui: &mut Ui,
    game: &GameEntry,
    width: f32,
    selected: bool,
    running: bool,
    show_info_btn: bool,
    lift_max: f32,
    art: &mut ArtManager,
    theme: &ThemeConfig,
) -> CardInteraction {
    let height = (width * 1.48).round();
    let (outer_rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let mut out = CardInteraction {
        hovered: resp.hovered(),
        ..Default::default()
    };

    // Key hover-lift animation to the game ID so sorting/filtering never bleeds lift to neighbors
    let anim_id = egui::Id::unique("olauncher_card_lift").with(&game.id);
    let anim_t = ui
        .ctx()
        .animate_bool_responsive(anim_id, resp.hovered() || selected);
    let lift = anim_t * lift_max;
    let rect = outer_rect.translate(Vec2::new(0.0, -lift));
    let radius = theme.card_radius.clamp(2.0, 22.0);
    let cr = CornerRadius::same(radius.round() as u8);

    // Outer ambient glow halo on hover/select
    if anim_t > 0.02 && theme.glow_intensity > 0.01 {
        let halo_a = anim_t * 0.24 * theme.glow_intensity;
        ui.painter().rect(
            rect.expand(3.5),
            CornerRadius::same((radius + 3.0).round() as u8),
            Color32::TRANSPARENT,
            Stroke::new(4.0, rgba(theme.glow, halo_a)),
            egui::StrokeKind::Outside,
        );
    }

    // Cover artwork / fallback
    draw_cover_art(ui.painter(), rect, game, art, radius, theme);

    // Smooth seam-free bottom readability scrim (GPU vertex-color mesh, exact edges!)
    let scrim_h = (height * 0.52).round();
    let scrim_top = rect.bottom() - scrim_h;
    let mut mesh = egui::Mesh::default();
    let inset = (radius * 0.35).min(4.0);
    let y_stops = [
        (scrim_top, 0u8, 0.0f32),
        (scrim_top + scrim_h * 0.38, 66u8, 0.0),
        (scrim_top + scrim_h * 0.72, 188u8, 0.0),
        (rect.bottom() - 2.0, 236u8, inset * 0.5),
    ];
    for &(y, a, x_in) in &y_stops {
        let c = Color32::from_rgba_unmultiplied(8, 9, 13, a);
        mesh.colored_vertex(Pos2::new(rect.left() + x_in, y), c);
        mesh.colored_vertex(Pos2::new(rect.right() - x_in, y), c);
    }
    for row in 0..3u32 {
        let i = row * 2;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    ui.painter().add(egui::Shape::mesh(mesh));

    // Top-left source badge
    if theme.show_card_badges {
        let badge_col = game.source.badge_rgb();
        let code = game
            .platform_tag
            .as_deref()
            .unwrap_or_else(|| game.source.short_code());
        let short: String = code.chars().take(6).collect();
        let b_rect = Rect::from_min_size(
            rect.left_top() + Vec2::new(8.0, 8.0),
            Vec2::new(
                (short.chars().count() as f32 * 6.4 + 14.0).clamp(32.0, 68.0),
                19.0,
            ),
        );
        let badge_alpha = (theme.surface_opacity.clamp(0.45, 1.0) * 210.0).round() as u8;
        ui.painter().rect_filled(
            b_rect,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(10, 12, 16, badge_alpha),
        );
        ui.painter().rect_stroke(
            b_rect,
            CornerRadius::same(6),
            Stroke::new(0.8, rgba(badge_col, 0.55)),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            b_rect.center(),
            Align2::CENTER_CENTER,
            short,
            mono_font(9.5),
            rgb(badge_col),
        );
    }

    // Running live dot
    if running {
        let r_rect = Rect::from_min_size(
            rect.right_top() + Vec2::new(-58.0, 8.0),
            Vec2::new(50.0, 19.0),
        );
        ui.painter()
            .rect_filled(r_rect, CornerRadius::same(6), rgba([52, 224, 138], 0.22));
        ui.painter().rect_stroke(
            r_rect,
            CornerRadius::same(6),
            Stroke::new(0.8, rgb([66, 238, 148])),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            r_rect.center(),
            Align2::CENTER_CENTER,
            "LIVE",
            mono_font(9.5),
            rgb([106, 250, 174]),
        );
    } else if !game.installed {
        let o_rect = Rect::from_min_size(
            rect.right_top() + Vec2::new(-64.0, 8.0),
            Vec2::new(56.0, 19.0),
        );
        ui.painter()
            .rect_filled(o_rect, CornerRadius::same(6), rgba([244, 174, 88], 0.22));
        ui.painter().rect_stroke(
            o_rect,
            CornerRadius::same(6),
            Stroke::new(0.8, rgb([244, 174, 88])),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            o_rect.center(),
            Align2::CENTER_CENTER,
            "OFFLINE",
            mono_font(9.0),
            rgb([250, 206, 128]),
        );
    } else if theme.show_drive_badges && !game.drive.is_empty() {
        let d_rect = Rect::from_min_size(
            rect.right_top() + Vec2::new(-34.0, 8.0),
            Vec2::new(26.0, 19.0),
        );
        let drive_alpha = (theme.surface_opacity.clamp(0.45, 1.0) * 195.0).round() as u8;
        ui.painter().rect_filled(
            d_rect,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(10, 12, 16, drive_alpha),
        );
        ui.painter().text(
            d_rect.center(),
            Align2::CENTER_CENTER,
            &game.drive,
            mono_font(9.5),
            rgb(theme.text_muted),
        );
    }

    // Favorite, Info (?), & Play overlays
    let fav_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 19.0, rect.bottom() - 52.0),
        Vec2::splat(26.0),
    );
    let info_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 19.0, rect.bottom() - 80.0),
        Vec2::splat(22.0),
    );
    let play_rect = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.center().y - 12.0),
        Vec2::splat(46.0),
    );
    let ptr = ui.input(|i| i.pointer.hover_pos());
    let fav_hover = ptr.is_some_and(|p| fav_rect.contains(p));
    let info_hover = show_info_btn && ptr.is_some_and(|p| info_rect.contains(p));
    let play_hover = ptr.is_some_and(|p| play_rect.contains(p));

    if show_info_btn && (resp.hovered() || selected) {
        ui.painter().circle_filled(
            info_rect.center(),
            10.5,
            Color32::from_rgba_unmultiplied(12, 14, 20, if info_hover { 235 } else { 188 }),
        );
        ui.painter().circle_stroke(
            info_rect.center(),
            10.5,
            Stroke::new(
                1.0,
                rgba(theme.accent, if info_hover { 0.95 } else { 0.55 }),
            ),
        );
        ui.painter().text(
            info_rect.center(),
            Align2::CENTER_CENTER,
            "?",
            semi_font(11.5),
            if info_hover {
                rgb(theme.accent)
            } else {
                rgb(theme.text)
            },
        );
    }

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().circle_filled(
            play_rect.center(),
            if play_hover { 25.0 } else { 22.0 },
            rgba(theme.accent, if play_hover { 0.96 } else { 0.84 }),
        );
        paint_icon(
            ui.painter(),
            play_rect.center() + Vec2::new(2.0, 0.0),
            18.0,
            IconKind::Play,
            rgb(theme.bg),
        );
    }

    if resp.hovered() || game.favorite {
        let star_col = if game.favorite {
            rgb([250, 206, 86])
        } else if fav_hover {
            rgb(theme.text)
        } else {
            rgba(theme.text_muted, 0.72)
        };
        if resp.hovered() {
            ui.painter().circle_filled(
                fav_rect.center(),
                12.0,
                Color32::from_rgba_unmultiplied(12, 14, 20, if fav_hover { 225 } else { 170 }),
            );
        }
        paint_icon(
            ui.painter(),
            fav_rect.center(),
            13.0,
            IconKind::Star(game.favorite),
            star_col,
        );
    }

    // Bottom title & meta
    let text_x = rect.left() + 10.0;
    let max_text_w = rect.width() - 20.0;
    let title_galley = ui.painter().layout(
        game.title.clone(),
        semi_font(12.5),
        rgb(theme.text),
        max_text_w,
    );
    let title_y = rect.bottom() - 39.0;
    let clip = ui.painter().with_clip_rect(Rect::from_min_max(
        Pos2::new(text_x, title_y - 2.0),
        Pos2::new(rect.right() - 10.0, title_y + 18.0),
    ));
    clip.galley(Pos2::new(text_x, title_y), title_galley, rgb(theme.text));

    let meta = if game.playtime_secs > 0 || game.last_played_epoch > 0 {
        format!("{} · {}", game.format_playtime(), game.format_size())
    } else if game.size_bytes > 0 {
        game.format_size()
    } else {
        game.source.label().to_string()
    };
    ui.painter().text(
        Pos2::new(text_x, rect.bottom() - 16.0),
        Align2::LEFT_CENTER,
        meta,
        body_font(10.5),
        rgb(theme.text_muted),
    );

    // Crisp outer border
    let stroke_col = if selected {
        rgb(theme.accent)
    } else if resp.hovered() {
        rgba(theme.accent, 0.72)
    } else {
        rgba(theme.border, theme.border_opacity)
    };
    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(if selected { 1.8 } else { 1.0 }, stroke_col),
        egui::StrokeKind::Inside,
    );

    if resp.clicked() {
        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
            if show_info_btn && info_rect.contains(p) {
                out.info_clicked = true;
            } else if play_rect.contains(p) {
                out.play_clicked = true;
            } else if fav_rect.contains(p) {
                out.fav_clicked = true;
            } else {
                out.clicked = true;
            }
        } else {
            out.clicked = true;
        }
    }
    if resp.double_clicked() {
        out.play_clicked = true;
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, &game.title)
    });
    attach_game_context_menu(&resp, game, &mut out);

    out
}

pub fn render_game_row(
    ui: &mut Ui,
    game: &GameEntry,
    selected: bool,
    running: bool,
    show_info_btn: bool,
    art: &mut ArtManager,
    theme: &ThemeConfig,
) -> CardInteraction {
    let row_h = 54.0;
    let avail_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, row_h), Sense::click());
    let mut out = CardInteraction {
        hovered: resp.hovered(),
        ..Default::default()
    };

    let bg = if selected {
        rgba(theme.accent, 0.14)
    } else if resp.hovered() {
        rgba(theme.surface_elevated, 0.85)
    } else {
        rgba(theme.surface, 0.45)
    };
    let border = if selected {
        rgba(theme.accent, 0.72)
    } else if resp.hovered() {
        rgba(theme.border, 0.75)
    } else {
        rgba(theme.border, theme.border_opacity * 0.35)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    // Thumb
    let thumb = Rect::from_min_size(rect.left_top() + Vec2::new(8.0, 6.0), Vec2::new(30.0, 42.0));
    draw_cover_art(ui.painter(), thumb, game, art, 5.0, theme);

    // Title & subtitle clipped so long titles never collide with right-hand columns
    let tx = thumb.right() + 14.0;
    let right_base = rect.right();
    let show_meta_cols = avail_w > 640.0;
    let text_max_right = if show_meta_cols {
        right_base - 325.0
    } else {
        right_base - 96.0
    };
    let text_clip = ui.painter().with_clip_rect(Rect::from_min_max(
        Pos2::new(tx, rect.top() + 2.0),
        Pos2::new(text_max_right.max(tx + 40.0), rect.bottom() - 2.0),
    ));
    text_clip.text(
        Pos2::new(tx, rect.center().y - 7.0),
        Align2::LEFT_CENTER,
        &game.title,
        semi_font(13.5),
        rgb(theme.text),
    );
    let sub = if running {
        format!("RUNNING · {} · {}", game.source.label(), game.drive)
    } else if !game.installed {
        format!("OFFLINE · {} · {}", game.source.label(), game.drive)
    } else {
        format!("{} · {}", game.source.label(), game.detection_reason)
    };
    text_clip.text(
        Pos2::new(tx, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        sub,
        body_font(10.5),
        if running {
            rgb([106, 250, 174])
        } else if !game.installed {
            rgb([244, 174, 88])
        } else {
            rgb(theme.text_muted)
        },
    );

    // Right columns
    if show_meta_cols {
        ui.painter().text(
            Pos2::new(right_base - 290.0, rect.center().y),
            Align2::CENTER_CENTER,
            &game.drive,
            mono_font(11.5),
            rgb(theme.text_muted),
        );
        ui.painter().text(
            Pos2::new(right_base - 220.0, rect.center().y),
            Align2::CENTER_CENTER,
            game.format_size(),
            mono_font(11.5),
            rgb(theme.text_muted),
        );
        ui.painter().text(
            Pos2::new(right_base - 140.0, rect.center().y),
            Align2::CENTER_CENTER,
            game.format_playtime(),
            body_font(11.5),
            rgb(theme.text_muted),
        );
    }

    let info_rect = Rect::from_center_size(
        Pos2::new(right_base - 104.0, rect.center().y),
        Vec2::splat(24.0),
    );
    let fav_rect = Rect::from_center_size(
        Pos2::new(right_base - 72.0, rect.center().y),
        Vec2::splat(28.0),
    );
    let play_rect = Rect::from_center_size(
        Pos2::new(right_base - 30.0, rect.center().y),
        Vec2::splat(32.0),
    );
    if show_info_btn {
        ui.painter()
            .circle_filled(info_rect.center(), 10.5, rgba(theme.surface_elevated, 0.9));
        ui.painter().circle_stroke(
            info_rect.center(),
            10.5,
            Stroke::new(1.0, rgba(theme.accent, 0.45)),
        );
        ui.painter().text(
            info_rect.center(),
            Align2::CENTER_CENTER,
            "?",
            semi_font(11.0),
            rgb(theme.text),
        );
    }
    paint_icon(
        ui.painter(),
        fav_rect.center(),
        14.0,
        IconKind::Star(game.favorite),
        if game.favorite {
            rgb([250, 206, 86])
        } else {
            rgba(theme.text_muted, 0.65)
        },
    );
    ui.painter().circle_filled(
        play_rect.center(),
        14.0,
        if resp.hovered() {
            rgb(theme.accent)
        } else {
            rgba(theme.accent, 0.24)
        },
    );
    paint_icon(
        ui.painter(),
        play_rect.center() + Vec2::new(1.5, 0.0),
        12.0,
        IconKind::Play,
        if resp.hovered() {
            rgb(theme.bg)
        } else {
            rgb(theme.accent)
        },
    );

    if resp.clicked() {
        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
            if show_info_btn && info_rect.contains(p) {
                out.info_clicked = true;
            } else if play_rect.contains(p) {
                out.play_clicked = true;
            } else if fav_rect.contains(p) {
                out.fav_clicked = true;
            } else {
                out.clicked = true;
            }
        } else {
            out.clicked = true;
        }
    }
    if resp.double_clicked() {
        out.play_clicked = true;
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, &game.title)
    });
    attach_game_context_menu(&resp, game, &mut out);

    out
}
