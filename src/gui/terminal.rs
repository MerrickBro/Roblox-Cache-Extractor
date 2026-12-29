use crate::{config, logic};
use egui::{Color32 as C, *};
const BLUE: C = C::from_rgb(176, 224, 255);
const MINT: C = C::from_rgb(176, 255, 224);
const NAVY: C = C::from_rgb(8, 14, 22);
const EDGE: C = C::from_rgb(68, 97, 115);
const PALE: C = C::from_rgb(163, 184, 202);
const BLACK: C = C::from_rgb(3, 8, 13);
pub fn accent(ui: &Ui) -> C {
    ui.visuals().selection.stroke.color
}
pub fn muted(ui: &Ui) -> C {
    if ui.visuals().dark_mode {
        PALE
    } else {
        C::from_rgb(61, 83, 103)
    }
}
pub fn edge(ctx: &Context) -> C {
    if ctx.style().visuals.dark_mode {
        EDGE
    } else {
        C::from_rgb(129, 152, 164)
    }
}
pub fn install_fonts(cc: &eframe::CreationContext<'_>, mut font: FontDefinitions) {
    font.font_data.insert(
        "3270".into(),
        FontData::from_static(include_bytes!("../../assets/3270-Regular.ttf")).into(),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        font.families
            .get_mut(&family)
            .unwrap()
            .insert(0, "3270".into());
    }
    cc.egui_ctx.set_fonts(font);
}
pub fn install_style(ctx: &Context, accent: &str) {
    ctx.data_mut(|d| d.insert_temp(Id::new("accent"), accent.to_owned()));
    for theme in [Theme::Dark, Theme::Light] {
        ctx.style_mut_of(theme, |s| {
            s.spacing.item_spacing = vec2(8., 8.);
            s.spacing.button_padding = vec2(11., 6.);
            s.spacing.interact_size.y = 32.;
            for (style, size) in [
                (TextStyle::Heading, 23.),
                (TextStyle::Body, 18.),
                (TextStyle::Button, 17.),
                (TextStyle::Small, 15.),
                (TextStyle::Monospace, 18.),
            ] {
                s.text_styles.insert(style, FontId::monospace(size));
            }
            let v = &mut s.visuals;
            v.window_corner_radius = CornerRadius::ZERO;
            v.menu_corner_radius = CornerRadius::ZERO;
            let dark = theme == Theme::Dark;
            let normal = if dark { BLUE } else { C::from_rgb(14, 55, 77) };
            let edge = if dark {
                EDGE
            } else {
                C::from_rgb(122, 144, 158)
            };
            let highlight = match (accent, dark) {
                ("blue", true) => C::from_rgb(120, 201, 255),
                ("blue", false) => C::from_rgb(0, 79, 145),
                ("amber", true) => C::from_rgb(255, 200, 114),
                ("amber", false) => C::from_rgb(139, 68, 0),
                (_, true) => MINT,
                _ => C::from_rgb(0, 93, 76),
            };
            let selected = if dark {
                C::from_rgb(22, 56, 62)
            } else {
                C::from_rgb(184, 231, 223)
            };
            if dark {
                v.panel_fill = NAVY;
                v.window_fill = NAVY;
                v.extreme_bg_color = C::BLACK;
                v.text_edit_bg_color = Some(C::BLACK);
                v.faint_bg_color = C::from_rgb(12, 22, 32);

                v.weak_text_color = Some(PALE);
            }
            v.hyperlink_color = highlight;
            v.selection.bg_fill = selected;
            v.selection.stroke = Stroke::new(1.0_f32, highlight);
            for (n, w) in [
                &mut v.widgets.noninteractive,
                &mut v.widgets.inactive,
                &mut v.widgets.hovered,
                &mut v.widgets.active,
                &mut v.widgets.open,
            ]
            .iter_mut()
            .enumerate()
            {
                w.corner_radius = CornerRadius::ZERO;
                w.expansion = 0.;
                w.fg_stroke = Stroke::new(1.5_f32, if n <= 1 { normal } else { highlight });
                w.bg_fill = if n > 1 {
                    selected
                } else if dark {
                    BLACK
                } else {
                    C::WHITE
                };
                w.weak_bg_fill = w.bg_fill;
                w.bg_stroke = Stroke::new(1.0_f32, if n <= 1 { edge } else { highlight });
            }
        });
    }
}
pub fn button(ui: &mut Ui, text: &str, active: bool) -> Response {
    let mut b = Button::new(text);
    if active {
        let a = accent(ui);
        b = Button::new(RichText::new(format!("> {text}")).color(a))
            .fill(if ui.visuals().dark_mode {
                C::from_rgb(13, 36, 35)
            } else {
                C::from_rgb(196, 245, 233)
            })
            .stroke(Stroke::new(1.0_f32, a));
    }
    ui.add(b)
}
pub fn header(ui: &mut Ui, enabled: bool, hint: &str) -> Response {
    ui.horizontal(|ui| {
        ui.label(RichText::new(">").size(31.).color(accent(ui)));
        ui.label(RichText::new("MERRICK'S ROEXTRACT").size(30.));
        ui.colored_label(muted(ui), " //  LOCAL CACHE");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = RichText::new(format!("v{}", super::VERSION))
                .color(accent(ui))
                .underline();
            ui.add_enabled(enabled, Link::new(text))
                .on_hover_text(hint)
                .on_disabled_hover_text("Wait for the current task to finish")
        })
        .inner
    })
    .inner
}
pub fn rule(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.), Sense::hover());
    let color = edge(ui.ctx());
    let mut x = rect.left();
    while x < rect.right() {
        ui.painter().hline(
            x..=(x + 18.).min(rect.right()),
            rect.center().y,
            Stroke::new(1.5_f32, color),
        );
        x += 24.;
    }
}
pub fn footer(ui: &mut Ui) {
    let status = config::autosave(ui.ctx());
    Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(Stroke::new(1.0_f32, edge(ui.ctx())))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.colored_label(accent(ui), ">");
                let text = logic::get_status();
                ui.add(Label::new(text.to_uppercase()).truncate());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.colored_label(
                        if status.contains("FAILED") {
                            C::LIGHT_RED
                        } else {
                            accent(ui)
                        },
                        status,
                    );
                    if logic::task_running() || logic::get_list_task_running() {
                        ui.add(
                            ProgressBar::new(logic::get_progress())
                                .desired_width(140.)
                                .desired_height(8.),
                        );
                    } else if ui.available_width() > 300. {
                        ui.colored_label(muted(ui), "CTRL + 1-8  SWITCH TABS   ");
                    }
                });
            });
        });
}
