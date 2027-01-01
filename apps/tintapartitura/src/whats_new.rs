//! What's new: the changes of this release, shown by itself the first time it starts and again
//! from the Help tab. It looks as the same window does in the other Tinta Office apps: a header
//! washed with the app's colour (its badge, its name, the title and what kind of version this
//! is), the changes as a numbered list, and Close in the app's colour.

use eframe::egui::{self, Align, Color32, CornerRadius, FontId, Frame, Id, Layout, Margin, RichText, Sense, Stroke, pos2, vec2};

use crate::window::Viewer;
use tintapartitura::text::tr;

/// The release this list describes; a later one is shown by itself once again.
pub const RELEASE: &str = "preview-6";
const TITLE: &str = "What’s new in Preview 6";
const INTRO: &str = "A test version: work on copies of your scores. It does not play sound yet.";

/// Each change: a short title and a sentence.
const NEWS: &[(&str, &str)] = &[
    (
        "Write music",
        "Notes and chords from the keyboard or with a double click, lyrics, chord symbols, dynamics and slurs.",
    ),
    (
        "Edit",
        "Select several notes, copy, paste, repeat or drag them, transpose, and change the key and the meter.",
    ),
    ("Open and save MusicXML", "Saving leaves what you did not change as it was."),
    ("Print", "The whole score or each part as PDF, with a check before printing."),
    (
        "Make it yours",
        "Your own templates and shortcuts, a recovery copy and a search for every command.",
    ),
    (
        "AI assistants",
        "They can work on your scores over MCP, only in the folders you choose.",
    ),
];

const MAX_WIDTH: f32 = 520.0;
/// The list scrolls past this share of the window's height.
const MAX_HEIGHT_SHARE: f32 = 0.6;
/// The window's corners.
const RADIUS: u8 = 14;
/// The app's colour (its icon's), light and dark: the badge, the numbers and Close.
const ACCENT: [Color32; 2] = [Color32::from_rgb(0x6B, 0x3A, 0x7D), Color32::from_rgb(0xC0, 0x95, 0xD0)];

/// The window's colours: Tinta Office's neutrals, light or dark, with the app's colour, so that
/// it looks the same whichever theme the app has.
struct Look {
    card: Color32,
    header: Color32,
    pill: Color32,
    text: Color32,
    weak: Color32,
    border: Color32,
    accent: Color32,
    accent_text: Color32,
    accent_soft: Color32,
    on_accent: Color32,
}

impl Look {
    fn new(dark: bool) -> Self {
        let accent = ACCENT[usize::from(dark)];
        let (card, text, weak, border) = if dark {
            (
                Color32::from_rgb(0x2A, 0x26, 0x27),
                Color32::from_rgb(0xEC, 0xE8, 0xDF),
                Color32::from_rgb(0xB8, 0xB3, 0xB0),
                Color32::from_rgb(0x45, 0x3E, 0x3E),
            )
        } else {
            (
                Color32::WHITE,
                Color32::from_rgb(0x1F, 0x24, 0x30),
                Color32::from_rgb(0x5C, 0x5E, 0x66),
                Color32::from_rgb(0xE6, 0xE1, 0xE0),
            )
        };
        Look {
            card,
            header: mix(card, accent, if dark { 0.14 } else { 0.08 }),
            pill: mix(card, accent, if dark { 0.26 } else { 0.15 }),
            text,
            weak,
            border,
            accent,
            accent_text: if dark {
                mix(accent, Color32::WHITE, 0.25)
            } else {
                mix(accent, Color32::BLACK, 0.12)
            },
            accent_soft: mix(card, accent, if dark { 0.28 } else { 0.14 }),
            on_accent: if dark {
                Color32::from_rgb(0x14, 0x12, 0x12)
            } else {
                Color32::WHITE
            },
        }
    }
}

/// `a` moved `share` (0 to 1) of the way to `b`.
fn mix(a: Color32, b: Color32, share: f32) -> Color32 {
    let s = share.clamp(0.0, 1.0);
    let channel = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * s).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(channel(a.r(), b.r()), channel(a.g(), b.g()), channel(a.b(), b.b()))
}

/// The app's badge: a rounded square in its colour with a four-pointed star, "new".
fn badge(ui: &mut egui::Ui, look: &Look) {
    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, look.accent);
    let m = rect.center();
    let (far, near) = (8.5, 2.4);
    let points = [
        pos2(m.x, m.y - far),
        pos2(m.x + near, m.y - near),
        pos2(m.x + far, m.y),
        pos2(m.x + near, m.y + near),
        pos2(m.x, m.y + far),
        pos2(m.x - near, m.y + near),
        pos2(m.x - far, m.y),
        pos2(m.x - near, m.y - near),
    ];
    // A fan from the middle: the star is not convex, but every point sees the middle.
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(m, look.on_accent);
    for point in points {
        mesh.colored_vertex(point, look.on_accent);
    }
    for i in 0..8u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 8);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The cross in the header's corner; `true` when clicked.
fn close_cross(ui: &mut egui::Ui, look: &Look, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 8.0, look.pill);
    }
    let color = if response.hovered() { look.accent_text } else { look.weak };
    let cross = rect.shrink(10.0);
    let stroke = Stroke::new(1.6, color);
    ui.painter().line_segment([cross.left_top(), cross.right_bottom()], stroke);
    ui.painter().line_segment([cross.right_top(), cross.left_bottom()], stroke);
    response.on_hover_text(tip).clicked()
}

/// One change: its number in a soft circle of the app's colour, its title and its sentence.
fn item(ui: &mut egui::Ui, look: &Look, number: usize, title: &str, text: &str) {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 13.0, look.accent_soft);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            number.to_string(),
            FontId::proportional(12.5),
            look.accent_text,
        );
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.add_space(3.0);
            ui.add(egui::Label::new(RichText::new(title).size(15.0).color(look.text)).wrap());
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(text).size(13.5).color(look.weak)).wrap());
        });
    });
}

/// Close: the app's colour, a little darker (lighter in the dark) under the pointer.
fn primary(ui: &mut egui::Ui, look: &Look, label: &str) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(14.0), look.on_accent);
    let (rect, response) = ui.allocate_exact_size(vec2((galley.size().x + 40.0).max(104.0), 36.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let toward = if look.on_accent == Color32::WHITE {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    let fill = if response.is_pointer_button_down_on() {
        mix(look.accent, toward, 0.2)
    } else if response.hovered() {
        mix(look.accent, toward, 0.1)
    } else {
        look.accent
    };
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.5),
            10.0,
            Stroke::new(2.0, look.accent_soft),
            egui::StrokeKind::Outside,
        );
    }
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, look.on_accent);
    response
}

impl Viewer {
    /// Opens the list by itself the first time this release starts, after the question about
    /// error reports, and draws it while it is open. Close, Esc or a click outside closes it.
    pub(crate) fn whats_new(&mut self, ctx: &egui::Context) {
        let prefs = self.store.get();
        let asking = crate::tinta_report::available() && prefs.reports.consent.is_none();
        // Close takes the keyboard focus when the window opens.
        let focus = Id::unique("whats new focus");
        if !asking && prefs.general.seen_news != RELEASE {
            self.store.update(|prefs| RELEASE.clone_into(&mut prefs.general.seen_news));
            self.news = true;
        }
        if !self.news {
            ctx.data_mut(|data| data.remove::<bool>(focus));
            return;
        }
        let lang = self.lang;
        let style = ctx.global_style();
        let look = Look::new(style.visuals.dark_mode);
        let take_focus = ctx.data(|data| data.get_temp::<bool>(focus)).is_none();
        let screen = ctx.content_rect();
        let width = MAX_WIDTH.min(screen.width() - 48.0).max(260.0);
        let max_height = (screen.height() * MAX_HEIGHT_SHARE).max(160.0);
        let frame = Frame::new()
            .fill(look.card)
            .stroke(Stroke::new(1.0, look.border))
            .corner_radius(CornerRadius::same(RADIUS))
            .shadow(style.visuals.window_shadow)
            .inner_margin(Margin::ZERO);
        let modal = egui::Modal::new(Id::unique("whats new")).frame(frame).show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let mut close = false;
            let top = CornerRadius {
                nw: RADIUS,
                ne: RADIUS,
                sw: 0,
                se: 0,
            };
            Frame::new()
                .fill(look.header)
                .corner_radius(top)
                .inner_margin(Margin {
                    left: 24,
                    right: 14,
                    top: 14,
                    bottom: 20,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        badge(ui, &look);
                        ui.add_space(10.0);
                        ui.label(RichText::new("Tinta Partitura").size(13.5).color(look.accent_text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            close |= close_cross(ui, &look, tr(lang, "Close"))
                        });
                    });
                    ui.add_space(12.0);
                    ui.add(egui::Label::new(RichText::new(tr(lang, TITLE)).size(23.0).color(look.text)).wrap());
                    ui.add_space(10.0);
                    Frame::new()
                        .fill(look.pill)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(tr(lang, INTRO)).size(12.5).color(look.accent_text)).wrap());
                        });
                });
            Frame::new()
                .inner_margin(Margin {
                    left: 24,
                    right: 10,
                    top: 20,
                    bottom: 4,
                })
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(max_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            Frame::new()
                                .inner_margin(Margin {
                                    left: 0,
                                    right: 14,
                                    top: 0,
                                    bottom: 0,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    for (n, (title, text)) in NEWS.iter().enumerate() {
                                        item(ui, &look, n + 1, tr(lang, title), tr(lang, text));
                                        ui.add_space(16.0);
                                    }
                                });
                        });
                });
            let line = ui.cursor().top();
            ui.painter().hline(ui.max_rect().x_range(), line, Stroke::new(1.0, look.border));
            Frame::new()
                .inner_margin(Margin {
                    left: 24,
                    right: 24,
                    top: 14,
                    bottom: 16,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let button = primary(ui, &look, tr(lang, "Close"));
                        if take_focus {
                            button.request_focus();
                        }
                        close |= button.clicked();
                    });
                });
            close
        });
        ctx.data_mut(|data| data.insert_temp(focus, true));
        self.news = !(modal.inner || modal.should_close());
    }
}
