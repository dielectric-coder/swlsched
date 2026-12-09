//! The look, borrowed from sdroxide's classic theme: dark navy panels, cyan
//! accents, hot-pink cut-corner frames, Chakra Petch for chrome and Share
//! Tech Mono for figures (both SIL OFL — see assets/fonts/).

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Rect,
    Response, RichText, Sense, Shape, Stroke, TextStyle, Ui, pos2, vec2,
};

const fn c(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const BG_DEEP: Color32 = c(0x050810);
pub const PANEL: Color32 = c(0x0b111e);
pub const INPUT_BG: Color32 = c(0x04070e);
pub const FILL: Color32 = c(0x101a2c);
pub const FILL_HOVER: Color32 = c(0x17243c);
pub const FILL_ACTIVE: Color32 = c(0x1d2f4d);
pub const LINE: Color32 = c(0x1a2740);
pub const LINE_LIT: Color32 = c(0x2a4a66);
pub const TEXT: Color32 = c(0xb4c6da);
pub const TEXT_STRONG: Color32 = c(0xe8f4ff);
pub const TEXT_DIM: Color32 = c(0x8394a9);
pub const CYAN: Color32 = c(0x00d0f4);
pub const CYAN_DIM: Color32 = c(0x1d9cbe);
pub const PINK: Color32 = c(0xff2a55);
pub const YELLOW: Color32 = c(0xffd23f);
pub const GREEN: Color32 = c(0x46e07d);
pub const INK_ON_CYAN: Color32 = c(0x021019);
pub const FAINT_BG: Color32 = c(0x0e1626);
pub const ALERT: Color32 = c(0xff2a55);
pub const HAZARD: Color32 = c(0xffd23f);
pub const HAZARD_DARK: Color32 = c(0x161204);

/// Corner cut for panel frames / chips.
const FRAME_CUT: f32 = 10.0;
const CHIP_CUT: f32 = 5.0;
const BORDER_W: f32 = 1.2;

pub fn bold() -> FontFamily {
    FontFamily::Name("chakra-bold".into())
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(17.0, bold())),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(14.0, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = vec2(7.0, 5.0);
        style.spacing.button_padding = vec2(7.0, 3.0);
        style.spacing.interact_size.y = 20.0;
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 9.0,
            handle_min_length: 24.0,
            bar_inner_margin: 3.0,
            bar_outer_margin: 0.0,
            foreground_color: true,
            ..egui::style::ScrollStyle::solid()
        };

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = BG_DEEP;
        v.window_fill = PANEL;
        v.extreme_bg_color = INPUT_BG;
        v.faint_bg_color = FAINT_BG;
        v.code_bg_color = INPUT_BG;
        v.window_stroke = Stroke::new(1.0, PINK);
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_shadow = egui::epaint::Shadow::NONE;
        v.popup_shadow = egui::epaint::Shadow::NONE;
        v.selection.bg_fill = CYAN;
        v.selection.stroke = Stroke::new(1.0, INK_ON_CYAN);
        v.hyperlink_color = CYAN;
        v.warn_fg_color = YELLOW;
        v.error_fg_color = ALERT;
        v.text_cursor.stroke = Stroke::new(2.0, CYAN);

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PANEL;
        w.noninteractive.weak_bg_fill = PANEL;
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.bg_fill = FILL;
        w.inactive.weak_bg_fill = FILL;
        w.inactive.bg_stroke = Stroke::new(1.0, LINE_LIT);
        // Also the scrollbar handle colour (foreground_color: true).
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.bg_fill = FILL_HOVER;
        w.hovered.weak_bg_fill = FILL_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, CYAN_DIM);
        w.hovered.fg_stroke = Stroke::new(1.2, TEXT_STRONG);
        w.active.bg_fill = FILL_ACTIVE;
        w.active.weak_bg_fill = FILL_ACTIVE;
        w.active.bg_stroke = Stroke::new(1.0, CYAN);
        w.active.fg_stroke = Stroke::new(1.2, CYAN);
        w.open.bg_fill = FILL_ACTIVE;
        w.open.weak_bg_fill = FILL_ACTIVE;
        w.open.bg_stroke = Stroke::new(1.0, CYAN_DIM);
        w.open.fg_stroke = Stroke::new(1.0, TEXT_STRONG);
        for wv in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            wv.corner_radius = CornerRadius::ZERO;
        }
    });
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |f: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "chakra", include_bytes!("../assets/fonts/ChakraPetch-Regular.ttf"));
    add(&mut fonts, "chakra-bold", include_bytes!("../assets/fonts/ChakraPetch-SemiBold.ttf"));
    add(&mut fonts, "cyber-mono", include_bytes!("../assets/fonts/ShareTechMono-Regular.ttf"));

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "chakra".into());
    }
    if let Some(m) = fonts.families.get_mut(&FontFamily::Monospace) {
        m.insert(0, "cyber-mono".into());
    }
    let mut bold_stack = vec!["chakra-bold".to_string()];
    if let Some(prop) = fonts.families.get(&FontFamily::Proportional) {
        bold_stack.extend(prop.iter().cloned());
    }
    fonts.families.insert(bold(), bold_stack);
    ctx.set_fonts(fonts);
}

/// Pink six-sided outline with top-right and bottom-left corners cut; `mask`
/// (the surrounding background) covers the square fill corners.
pub fn paint_cut_border(p: &Painter, rect: Rect, color: Color32, mask: Color32) {
    let cut = FRAME_CUT.min(rect.height() * 0.4);
    let (l, r, t, b) = (rect.left(), rect.right(), rect.top(), rect.bottom());
    let h = BORDER_W / 2.0;
    let (lo, ro, to, bo) = (l + h, r - h, t + h, b - h);
    p.add(Shape::convex_polygon(vec![pos2(r - cut, t), pos2(r, t), pos2(r, t + cut)], mask, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![pos2(l, b - cut), pos2(l + cut, b), pos2(l, b)], mask, Stroke::NONE));
    p.add(Shape::closed_line(
        vec![
            pos2(lo, to),
            pos2(ro - cut, to),
            pos2(ro, to + cut),
            pos2(ro, bo),
            pos2(lo + cut, bo),
            pos2(lo, bo - cut),
        ],
        Stroke::new(BORDER_W, color),
    ));
}

/// A panel on the deep background, framed with the cut-corner border in
/// `accent`, filling the available width.
pub fn angled_frame<R>(ui: &mut Ui, accent: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let fill_slot = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui)
    });
    let rect = inner.response.rect;
    ui.painter().set(fill_slot, Shape::rect_filled(rect, 0.0, PANEL));
    paint_cut_border(ui.painter(), rect, accent, BG_DEEP);
    inner.inner
}

/// Frame for a floating window; pair with [`paint_window_border`].
pub fn window_frame() -> egui::Frame {
    egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(14)).stroke(Stroke::NONE)
}

pub fn paint_window_border(ctx: &egui::Context, resp: &Response) {
    let p = ctx.layer_painter(resp.layer_id);
    paint_cut_border(&p, resp.rect, PINK, BG_DEEP);
}

/// Angled chip button: cut top-left and bottom-right corners; `selected`
/// fills cyan with dark ink.
pub fn chip(ui: &mut Ui, selected: bool, text: impl Into<RichText>) -> Response {
    chip_colored(ui, selected, text, CYAN)
}

pub fn chip_colored(ui: &mut Ui, selected: bool, text: impl Into<RichText>, accent: Color32) -> Response {
    let text: RichText = text.into();
    let pad = ui.spacing().button_padding + vec2(4.0, 1.0);
    let galley = egui::WidgetText::from(text.clone()).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        TextStyle::Button,
    );
    let size = galley.size() + 2.0 * pad;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (fill, stroke, ink) = if selected {
            (accent, accent, INK_ON_CYAN)
        } else if resp.is_pointer_button_down_on() {
            (FILL_ACTIVE, accent, accent)
        } else if hovered {
            (FILL_HOVER, accent, TEXT_STRONG)
        } else {
            (FILL, LINE_LIT, TEXT)
        };
        let k = CHIP_CUT.min(rect.height() * 0.35);
        let (l, r, t, b) = (rect.left(), rect.right(), rect.top(), rect.bottom());
        let pts = vec![pos2(l + k, t), pos2(r, t), pos2(r, b - k), pos2(r - k, b), pos2(l, b), pos2(l, t + k)];
        ui.painter().add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
        ui.painter().add(Shape::closed_line(pts, Stroke::new(1.0, stroke)));
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, ink);
    }
    resp
}

/// 45° yellow/black hazard stripes filling `rect`.
pub fn hazard_stripes(p: &Painter, rect: Rect, stripe_w: f32) {
    let clip = p.with_clip_rect(rect);
    let h = rect.height();
    let mut x = rect.left() - h;
    let mut k = 0;
    while x < rect.right() + stripe_w {
        let color = if k % 2 == 0 { HAZARD } else { HAZARD_DARK };
        clip.add(Shape::convex_polygon(
            vec![
                pos2(x, rect.bottom()),
                pos2(x + h, rect.top()),
                pos2(x + h + stripe_w, rect.top()),
                pos2(x + stripe_w, rect.bottom()),
            ],
            color,
            Stroke::NONE,
        ));
        x += stripe_w;
        k += 1;
    }
}

/// Small caps-style caption used above fields and in the detail card.
pub fn caption(text: &str) -> RichText {
    RichText::new(text.to_uppercase()).size(11.0).color(CYAN_DIM).family(bold())
}
