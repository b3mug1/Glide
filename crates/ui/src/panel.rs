use std::collections::HashMap;

use aeroswitch_core::{IconKey, InputEvent, Rgba, State, ThemeTokens, WindowEntry};
use egui::{
    epaint::StrokeKind, Align2, Color32, CornerRadius, FontId, Frame, Id, Margin, Rect, Sense,
    Stroke, Vec2,
};

use crate::RenderModel;

/// Проектные defaults из раздела 6 ТЗ (подлежат UX-тестированию).
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub icon: f32,
    pub cell_pad: f32,
    pub margin: f32,
    pub radius: u8,
    pub label_h: f32,
    /// Высота области превью над рядом иконок; 0 — превью отключено.
    pub preview_h: f32,
}

/// Минимальная ширина содержимого панели, когда включено превью.
const PREVIEW_MIN_CONTENT: f32 = 320.0;
const PREVIEW_GAP: f32 = 8.0;

impl Default for Metrics {
    fn default() -> Self {
        Self {
            icon: 56.0,
            cell_pad: 12.0,
            margin: 20.0,
            radius: 22,
            label_h: 24.0,
            preview_h: 0.0,
        }
    }
}

impl Metrics {
    fn cell(&self) -> Vec2 {
        Vec2::splat(self.icon + 2.0 * self.cell_pad)
    }
}

/// Всё, что меняется между кадрами и темами: цвета, прозрачность, анимации.
#[derive(Clone, Copy, Debug)]
pub struct PanelStyle {
    pub metrics: Metrics,
    pub theme: ThemeTokens,
    /// Альфа фона панели. 255 — непрозрачный fallback; меньше — когда под панелью системный blur.
    pub background_alpha: u8,
    /// Общая непрозрачность (анимация появления/исчезновения), 0..=1.
    pub opacity: f32,
    /// Длительность анимации выбора; 0 — без анимации (Reduce Motion).
    pub select_secs: f32,
    /// Backend показывает превью в области над иконками (иначе рисуется placeholder).
    pub preview_ready: bool,
}

/// Результат кадра: реакция пользователя и область для превью (логические пиксели окна).
#[derive(Clone, Copy, Debug, Default)]
pub struct PanelOutput {
    pub action: Option<UserAction>,
    pub preview_rect: Option<Rect>,
}

/// Реакция пользователя на панель, кроме клавиатуры.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserAction {
    /// Клик по элементу: выделить и подтвердить.
    Click(usize),
    Input(InputEvent),
}

/// Размер окна панели в логических пикселях для `count` элементов, не шире `max_width`.
pub fn panel_size(count: usize, m: &Metrics, max_width: f32) -> Vec2 {
    let cell = m.cell();
    let mut content = count.max(1) as f32 * cell.x;
    let mut height = cell.y + m.label_h + 2.0 * m.margin;
    if m.preview_h > 0.0 {
        content = content.max(PREVIEW_MIN_CONTENT);
        height += m.preview_h + PREVIEW_GAP;
    }
    let width = (content + 2.0 * m.margin).min(max_width.max(2.0 * m.margin + cell.x));
    Vec2::new(width, height)
}

fn color(c: Rgba, k: f32) -> Color32 {
    let [r, g, b, a] = c.0;
    Color32::from_rgba_unmultiplied(r, g, b, (f32::from(a) * k.clamp(0.0, 1.0)).round() as u8)
}

/// Рисует панель во весь viewport.
pub fn show_panel(
    ctx: &egui::Context,
    model: &RenderModel<'_>,
    st: &PanelStyle,
    icons: &HashMap<IconKey, egui::TextureId>,
) -> PanelOutput {
    let m = &st.metrics;
    let mut action = None;
    let mut preview_rect = None;
    let frame = Frame::NONE
        .fill(color(
            st.theme.background.with_alpha(st.background_alpha),
            st.opacity,
        ))
        .stroke(Stroke::new(1.0_f32, color(st.theme.border, st.opacity)))
        .corner_radius(CornerRadius::same(m.radius))
        .inner_margin(Margin::same(m.margin as i8));
    // Во время появления/исчезновения выделение не «ездит».
    let select_secs = if model.state == State::Visible {
        st.select_secs
    } else {
        0.0
    };

    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
        let cell = m.cell();
        if m.preview_h > 0.0 {
            let (rect, _) = ui
                .allocate_exact_size(Vec2::new(ui.available_width(), m.preview_h), Sense::hover());
            if !st.preview_ready {
                // Placeholder: окно недоступно для превью (свёрнуто, защищено, backend выключен).
                let p = ui.painter();
                p.rect_filled(
                    rect,
                    CornerRadius::same(12),
                    color(st.theme.selection, 0.5 * st.opacity),
                );
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "Превью недоступно",
                    FontId::proportional(13.0),
                    color(st.theme.foreground, 0.6 * st.opacity),
                );
            }
            preview_rect = Some(rect);
            ui.add_space(PREVIEW_GAP);
        }
        egui::ScrollArea::horizontal()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .max_height(cell.y)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let origin = ui.cursor().min;
                if let Some(sel) = model.selected {
                    // Плавающая подложка выделения (раздел 6): едет к выбранной ячейке.
                    let x = ctx.animate_value_with_time(
                        Id::new("aeroswitch_selection_x"),
                        sel as f32 * cell.x,
                        select_secs,
                    );
                    let bg = Rect::from_min_size(origin + Vec2::new(x, 0.0), cell).shrink(2.0);
                    let p = ui.painter();
                    p.rect_filled(
                        bg,
                        CornerRadius::same(16),
                        color(st.theme.selection, st.opacity),
                    );
                    p.rect_stroke(
                        bg,
                        CornerRadius::same(16),
                        Stroke::new(1.0_f32, color(st.theme.accent, 0.55 * st.opacity)),
                        StrokeKind::Inside,
                    );
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for (i, item) in model.items.iter().enumerate() {
                        let selected = model.selected == Some(i);
                        // Без FOCUSABLE: Tab обрабатываем сами, а не как смену фокуса egui.
                        let (rect, resp) = ui.allocate_exact_size(cell, Sense::CLICK);
                        if selected {
                            ui.scroll_to_rect(rect, None);
                        }
                        let scale = ctx.animate_value_with_time(
                            Id::new(("aeroswitch_icon_scale", i)),
                            if selected { 1.1 } else { 1.0 },
                            select_secs,
                        );
                        if resp.hovered() && !selected {
                            ui.painter().rect_filled(
                                rect.shrink(2.0),
                                CornerRadius::same(16),
                                color(st.theme.selection, 0.4 * st.opacity),
                            );
                        }
                        draw_icon(
                            ui,
                            rect,
                            item,
                            scale,
                            st,
                            icons.get(&item.icon_key).copied(),
                        );
                        if resp.clicked() {
                            action = Some(UserAction::Click(i));
                        }
                    }
                });
            });
        if let Some(sel) = model.selected.and_then(|i| model.items.get(i)) {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(short_title(&sel.title))
                        .size(14.0)
                        .color(color(st.theme.foreground, st.opacity)),
                );
            });
        }
    });
    PanelOutput {
        action,
        preview_rect,
    }
}

fn draw_icon(
    ui: &egui::Ui,
    rect: Rect,
    item: &WindowEntry,
    scale: f32,
    st: &PanelStyle,
    texture: Option<egui::TextureId>,
) {
    let m = &st.metrics;
    let p = ui.painter();
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(m.icon * scale));
    if let Some(tex) = texture {
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        p.image(
            tex,
            icon_rect,
            uv,
            Color32::WHITE.gamma_multiply(st.opacity.clamp(0.0, 1.0)),
        );
        return;
    }
    // Fallback при отсутствии иконки: цветная плитка с первой буквой заголовка.
    p.rect_filled(
        icon_rect,
        CornerRadius::same(13),
        mock_color(item.icon_key.0, st.opacity),
    );
    let letter = item
        .title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    p.text(
        icon_rect.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::proportional(m.icon * 0.45 * scale),
        color(Rgba([255, 255, 255, 255]), st.opacity),
    );
}

/// Mock-иконка: детерминированный цвет по ключу (пока нет настоящих иконок).
fn mock_color(key: u32, opacity: f32) -> Color32 {
    let hue = (key.wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32;
    let c: Color32 = egui::ecolor::Hsva::new(hue, 0.55, 0.72, 1.0).into();
    c.gamma_multiply(opacity.clamp(0.0, 1.0))
}

fn short_title(title: &str) -> String {
    const MAX: usize = 48;
    if title.chars().count() <= MAX {
        title.to_owned()
    } else {
        title
            .chars()
            .take(MAX - 1)
            .chain(std::iter::once('…'))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_grows_with_items_and_is_clamped() {
        let m = Metrics::default();
        let one = panel_size(1, &m, 1000.0);
        let five = panel_size(5, &m, 1000.0);
        assert!(five.x > one.x);
        assert_eq!(one.y, five.y);
        assert_eq!(panel_size(30, &m, 1000.0).x, 1000.0);
        assert!(panel_size(0, &m, 1000.0).x >= one.x);
    }

    #[test]
    fn short_title_truncates_on_char_boundary() {
        assert_eq!(short_title("abc"), "abc");
        let long = "ж".repeat(60);
        let s = short_title(&long);
        assert_eq!(s.chars().count(), 48);
        assert!(s.ends_with('…'));
    }

    #[test]
    fn fade_scales_alpha_only() {
        let c = color(Rgba([10, 20, 30, 200]), 0.5);
        assert_eq!(c, Color32::from_rgba_unmultiplied(10, 20, 30, 100));
        assert_eq!(color(Rgba([1, 2, 3, 255]), 0.0).a(), 0);
        assert_eq!(color(Rgba([1, 2, 3, 255]), 7.0).a(), 255);
    }

    #[test]
    fn mock_colors_are_stable() {
        assert_eq!(mock_color(7, 1.0), mock_color(7, 1.0));
    }
}
