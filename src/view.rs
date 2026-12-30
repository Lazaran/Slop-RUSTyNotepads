//! Window chrome: tab strip, menus, status bar, find/go-to bars, settings pane, dialogs.

use crate::app::{Action, Dialog, NotepadsApp};
use crate::encoding::TextEncoding;
use crate::line_ending::LineEnding;
use crate::settings::{SearchEngine, ThemeMode};
use crate::textops;
use crate::theme::{self, Palette};
use crate::{fonts, util};
use eframe::egui::{
    self, Align, Align2, Button, Color32, FontId, Frame, Key, Layout, Margin, Modifiers, Panel, Pos2, Rect,
    RichText, Sense, Stroke, Ui, Vec2, vec2,
};
use std::time::{Duration, Instant};

const TAB_HEIGHT: f32 = 34.0;

/// Icons are painted with shapes so they never depend on which glyphs the loaded fonts contain.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Menu,
    Plus,
    Settings,
    Close,
    Up,
    Down,
    ChevronRight,
    ChevronDown,
}

pub fn paint_icon(painter: &egui::Painter, icon: Icon, c: Pos2, color: Color32) {
    let s = Stroke::new(1.5, color);
    let line = |a: Vec2, b: Vec2| painter.line_segment([c + a, c + b], s);
    match icon {
        Icon::Menu => {
            for y in [-5.0, 0.0, 5.0] {
                line(vec2(-7.0, y), vec2(7.0, y));
            }
        }
        Icon::Plus => {
            line(vec2(-6.0, 0.0), vec2(6.0, 0.0));
            line(vec2(0.0, -6.0), vec2(0.0, 6.0));
        }
        Icon::Settings => {
            // Three sliders.
            for (y, knob) in [(-5.0, -3.0), (0.0, 3.0), (5.0, -1.0)] {
                line(vec2(-7.0, y), vec2(7.0, y));
                painter.circle_filled(c + vec2(knob, y), 2.4, color);
            }
        }
        Icon::Close => {
            line(vec2(-4.5, -4.5), vec2(4.5, 4.5));
            line(vec2(-4.5, 4.5), vec2(4.5, -4.5));
        }
        Icon::Up => {
            line(vec2(-5.0, 2.5), vec2(0.0, -2.5));
            line(vec2(0.0, -2.5), vec2(5.0, 2.5));
        }
        Icon::Down => {
            line(vec2(-5.0, -2.5), vec2(0.0, 2.5));
            line(vec2(0.0, 2.5), vec2(5.0, -2.5));
        }
        Icon::ChevronRight => {
            line(vec2(-2.5, -5.0), vec2(2.5, 0.0));
            line(vec2(2.5, 0.0), vec2(-2.5, 5.0));
        }
        Icon::ChevronDown => {
            line(vec2(-5.0, -2.5), vec2(0.0, 2.5));
            line(vec2(0.0, 2.5), vec2(5.0, -2.5));
        }
    }
}

/// A flat, painted icon button.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: Vec2, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let visuals = ui.visuals();
    let color = if resp.hovered() { visuals.strong_text_color() } else { visuals.text_color() };
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(2.0, 3.0)), 4.0, visuals.widgets.hovered.weak_bg_fill);
    }
    paint_icon(ui.painter(), icon, rect.center(), color);
    resp.on_hover_text(tooltip)
}

fn consume(ctx: &egui::Context, m: Modifiers, k: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(m, k))
}

/// Alt+letter shortcut. Some platforms also emit a text event for the letter (typing a stray
/// "p" into the document on Alt+P), so that event is swallowed along with the key press.
fn consume_alt(ctx: &egui::Context, k: Key) -> bool {
    ctx.input_mut(|i| {
        if i.consume_key(Modifiers::ALT, k) {
            let name = k.name();
            i.events.retain(|e| !matches!(e, egui::Event::Text(s) if s.eq_ignore_ascii_case(name)));
            true
        } else {
            false
        }
    })
}

impl eframe::App for NotepadsApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.is_dark = ui.visuals().dark_mode;
        let pal = theme::palette(self.is_dark, self.settings.accent);

        self.frame_setup(&ctx);
        self.global_shortcuts(&ctx);
        self.draw(ui, &pal);
        self.process_actions(&ctx);
        self.overlays(&ctx);
        self.housekeeping(&ctx);
    }
}

impl NotepadsApp {
    fn frame_setup(&mut self, ctx: &egui::Context) {
        // Window close button / Alt+F4.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.actions.push(Action::Exit);
        }

        // Files dragged onto the window.
        let dropped: Vec<_> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for p in dropped {
            self.open_path(&p, false);
        }

        // Fonts / theme changes from the settings pane (or newly needed scripts).
        if self.applied_font != self.settings.font_family {
            fonts::apply(ctx, &self.settings.font_family, self.font_scripts);
            self.applied_font = self.settings.font_family.clone();
        }
        if self.applied_theme != (self.settings.theme, self.settings.accent) {
            theme::apply(ctx, &self.settings);
            self.applied_theme = (self.settings.theme, self.settings.accent);
        }

        let title = self.window_title();
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    fn global_shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            if consume(ctx, Modifiers::NONE, Key::Escape) {
                self.actions.push(Action::CloseDialog);
            }
            return;
        }
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let mut a = Vec::new();

        // More specific combinations first: `consume_key` treats extra Shift as a match.
        if consume(ctx, cmd_shift, Key::N) {
            a.push(Action::NewWindow);
        }
        if consume(ctx, cmd, Key::N) || consume(ctx, cmd, Key::T) {
            a.push(Action::NewTab);
        }
        if consume(ctx, cmd_shift, Key::Tab) {
            a.push(Action::PrevTab);
        }
        if consume(ctx, cmd, Key::Tab) {
            a.push(Action::NextTab);
        }
        if consume(ctx, cmd, Key::W) {
            a.push(Action::CloseTab(self.selected));
        }
        if consume(ctx, cmd_shift, Key::S) {
            a.push(Action::SaveAs);
        }
        if consume(ctx, cmd, Key::S) {
            a.push(Action::Save);
        }
        if consume(ctx, cmd, Key::O) {
            a.push(Action::Open);
        }
        if consume(ctx, cmd_shift, Key::R) {
            a.push(Action::Reload);
        }
        if consume(ctx, cmd_shift, Key::F) {
            a.push(Action::Find { replace: true });
        }
        if consume(ctx, cmd, Key::F) {
            a.push(Action::Find { replace: false });
        }
        if consume(ctx, cmd, Key::H) {
            a.push(Action::Find { replace: true });
        }
        if consume(ctx, cmd, Key::G) {
            a.push(Action::Goto);
        }
        if consume(ctx, cmd, Key::E) {
            a.push(Action::WebSearch);
        }
        if consume_alt(ctx, Key::P) {
            a.push(Action::TogglePreview);
        }
        if consume_alt(ctx, Key::D) {
            a.push(Action::ToggleDiff);
        }
        if consume_alt(ctx, Key::Z) {
            a.push(Action::ToggleWrap);
        }
        if consume(ctx, Modifiers::SHIFT, Key::F3) {
            a.push(Action::FindPrev);
        }
        if consume(ctx, Modifiers::NONE, Key::F3) {
            a.push(Action::FindNext);
        }
        if consume(ctx, Modifiers::NONE, Key::F1) {
            a.push(Action::ToggleSettings);
        }
        if consume(ctx, Modifiers::NONE, Key::F2) {
            a.push(Action::Rename);
        }
        if consume(ctx, Modifiers::NONE, Key::F5) {
            a.push(Action::InsertDateTime);
        }
        if consume(ctx, Modifiers::NONE, Key::F11) {
            a.push(Action::ToggleFullScreen);
        }
        for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9]
            .into_iter()
            .enumerate()
        {
            if consume(ctx, cmd, k) {
                // Ctrl+9 is "last tab" like in browsers; the original maps it to the 9th tab.
                a.push(Action::SelectTab(i.min(self.tabs.len().saturating_sub(1))));
            }
        }
        if consume(ctx, cmd, Key::Equals) || consume(ctx, cmd, Key::Plus) {
            a.push(Action::ZoomIn);
        }
        if consume(ctx, cmd, Key::Minus) {
            a.push(Action::ZoomOut);
        }
        if consume(ctx, cmd, Key::Num0) {
            a.push(Action::ZoomReset);
        }
        if self.goto.open && consume(ctx, Modifiers::NONE, Key::Escape) {
            self.goto.open = false;
            self.focus_editor = true;
        } else if self.find.open && consume(ctx, Modifiers::NONE, Key::Escape) {
            self.find.open = false;
            self.tab_mut().find_highlight = None;
            self.focus_editor = true;
        } else if self.show_settings && consume(ctx, Modifiers::NONE, Key::Escape) {
            self.show_settings = false;
        }
        self.actions.extend(a);
    }

    fn draw(&mut self, ui: &mut Ui, pal: &Palette) {
        Panel::top("tabbar")
            .frame(Frame::new().fill(pal.chrome_bg))
            .show_separator_line(false)
            .exact_size(TAB_HEIGHT)
            .show(ui, |ui| self.tab_bar(ui, pal));

        if self.settings.show_status_bar {
            Panel::bottom("statusbar")
                .frame(Frame::new().fill(pal.chrome_bg).inner_margin(Margin::symmetric(10, 3)))
                .show_separator_line(false)
                .show(ui, |ui| self.status_bar(ui, pal));
        }

        if self.show_settings {
            Panel::right("settings")
                .default_size(330.0)
                .min_size(260.0)
                .resizable(true)
                .frame(Frame::new().fill(pal.chrome_bg).inner_margin(Margin::same(12)))
                .show(ui, |ui| self.settings_pane(ui));
        }

        let preview = {
            let t = self.tab();
            t.show_preview && t.is_markdown() && !t.show_diff
        };
        if preview {
            let half = (ui.available_width() / 2.0).max(200.0);
            Panel::right("md-preview")
                .default_size(half)
                .min_size(160.0)
                .resizable(true)
                .frame(Frame::new().fill(pal.editor_bg).inner_margin(Margin::symmetric(14, 0)))
                .show(ui, |ui| self.show_preview(ui));
        }

        egui::CentralPanel::default().frame(Frame::new().fill(pal.editor_bg)).show(ui, |ui| {
            if self.tab().show_diff {
                self.show_diff(ui, pal);
            } else {
                if self.find.open {
                    self.find_bar(ui, pal);
                }
                if self.goto.open {
                    self.goto_bar(ui);
                }
                self.show_editor(ui, pal);
            }
        });
    }

    // ---------------------------------------------------------------- tab bar

    fn tab_bar(&mut self, ui: &mut Ui, pal: &Palette) {
        let mut acts: Vec<Action> = Vec::new();
        let recent = self.settings.recent_files.clone();
        let wrap = self.tab().wrap;
        let n = self.tabs.len();

        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;

            // Main menu (hamburger).
            let menu_resp = icon_button(ui, Icon::Menu, vec2(44.0, TAB_HEIGHT), "Menu");
            egui::Popup::menu(&menu_resp).show(|ui| {
                menu_item(ui, &mut acts, "New tab", "Ctrl+N", Action::NewTab);
                menu_item(ui, &mut acts, "New window", "Ctrl+Shift+N", Action::NewWindow);
                menu_item(ui, &mut acts, "Open...", "Ctrl+O", Action::Open);
                ui.add_enabled_ui(!recent.is_empty(), |ui| {
                    ui.menu_button("Open recent", |ui| {
                        for p in &recent {
                            let label = util::file_name_of(std::path::Path::new(p));
                            if ui.button(label).on_hover_text(p).clicked() {
                                acts.push(Action::OpenRecent(p.clone()));
                                ui.close();
                            }
                        }
                    });
                });
                ui.separator();
                menu_item(ui, &mut acts, "Save", "Ctrl+S", Action::Save);
                menu_item(ui, &mut acts, "Save as...", "Ctrl+Shift+S", Action::SaveAs);
                menu_item(ui, &mut acts, "Save all", "", Action::SaveAll);
                menu_item(ui, &mut acts, "Reload from disk", "Ctrl+Shift+R", Action::Reload);
                menu_item(ui, &mut acts, "Rename...", "F2", Action::Rename);
                menu_item(ui, &mut acts, "Close tab", "Ctrl+W", Action::CloseTab(self.selected));
                ui.separator();
                menu_item(ui, &mut acts, "Find...", "Ctrl+F", Action::Find { replace: false });
                menu_item(ui, &mut acts, "Replace...", "Ctrl+H", Action::Find { replace: true });
                menu_item(ui, &mut acts, "Go to line...", "Ctrl+G", Action::Goto);
                menu_item(ui, &mut acts, "Insert date and time", "F5", Action::InsertDateTime);
                menu_item(ui, &mut acts, "Search selection in web", "Ctrl+E", Action::WebSearch);
                ui.separator();
                menu_toggle(ui, &mut acts, "Word wrap", "Alt+Z", wrap, Action::ToggleWrap);
                menu_item(ui, &mut acts, "Markdown preview", "Alt+P", Action::TogglePreview);
                menu_item(ui, &mut acts, "Show changes (diff)", "Alt+D", Action::ToggleDiff);
                menu_item(ui, &mut acts, "Full screen", "F11", Action::ToggleFullScreen);
                ui.separator();
                menu_item(ui, &mut acts, "Settings", "F1", Action::ToggleSettings);
                menu_item(ui, &mut acts, "About", "", Action::About);
                menu_item(ui, &mut acts, "Exit", "", Action::Exit);
            });

            // Tabs.
            let tabs_w = (ui.available_width() - 76.0).max(80.0);
            let mut new_rects = Vec::with_capacity(n);
            egui::ScrollArea::horizontal()
                .id_salt("tab-strip")
                .max_width(tabs_w)
                .auto_shrink([true, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        for i in 0..n {
                            let rect = self.draw_tab(ui, i, pal, &mut acts);
                            new_rects.push(rect);
                        }
                    });
                });
            self.tab_rects = new_rects;

            if icon_button(ui, Icon::Plus, vec2(36.0, TAB_HEIGHT), "New tab (Ctrl+N)").clicked() {
                acts.push(Action::NewTab);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Settings, vec2(40.0, TAB_HEIGHT), "Settings (F1)").clicked() {
                    acts.push(Action::ToggleSettings);
                }
            });
        });
        self.actions.extend(acts);
    }

    fn draw_tab(&mut self, ui: &mut Ui, i: usize, pal: &Palette, acts: &mut Vec<Action>) -> Rect {
        let (title, modified, tab_id, has_path) = {
            let t = &self.tabs[i];
            (t.title(), t.is_modified(), t.id, t.path.is_some())
        };
        let selected = i == self.selected;
        let font = FontId::proportional(13.0);
        let text_color = if selected { pal.text } else { pal.weak_text };

        let natural = ui.painter().layout_no_wrap(title.clone(), font.clone(), text_color).size().x;
        let w = (natural + 58.0).clamp(100.0, 230.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(w, TAB_HEIGHT), Sense::click_and_drag());

        let bg = if selected {
            pal.tab_bg_selected
        } else if resp.hovered() {
            pal.tab_bg_hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 0.0, bg);
        if selected {
            ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(rect.width(), 2.0)), 0.0, pal.accent);
        }

        // Title (single line, ellipsised).
        let mut job = egui::text::LayoutJob::single_section(title, egui::TextFormat::simple(font.clone(), text_color));
        job.wrap.max_width = w - 58.0;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.wrap.overflow_character = Some('…');
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let text_pos = Pos2::new(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(text_pos, galley, text_color);

        // Close button / modified dot.
        let close_rect = Rect::from_center_size(Pos2::new(rect.right() - 18.0, rect.center().y), vec2(20.0, 20.0));
        let close_resp = ui.interact(close_rect, ui.scope_id().with(("tab-close", tab_id)), Sense::click());
        let show_x = selected || resp.hovered() || close_resp.hovered();
        if modified && !close_resp.hovered() {
            ui.painter().circle_filled(close_rect.center(), 4.0, pal.modified);
        } else if show_x {
            if close_resp.hovered() {
                ui.painter().rect_filled(close_rect, 4.0, pal.weak_text.gamma_multiply(0.3));
            }
            let c = close_rect.center();
            let s = Stroke::new(1.3, pal.text);
            ui.painter().line_segment([c + vec2(-4.0, -4.0), c + vec2(4.0, 4.0)], s);
            ui.painter().line_segment([c + vec2(-4.0, 4.0), c + vec2(4.0, -4.0)], s);
        }

        if close_resp.clicked() || resp.middle_clicked() {
            acts.push(Action::CloseTab(i));
        } else if resp.clicked() {
            acts.push(Action::SelectTab(i));
        }
        if resp.on_hover_text(self.tabs[i].path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()).dragged() {
            if let Some(p) = ui.ctx().pointer_interact_pos() {
                if let Some(target) = self.tab_rects.iter().position(|r| r.x_range().contains(p.x)) {
                    if target != i {
                        acts.push(Action::MoveTab { from: i, to: target });
                    }
                }
            }
        }

        let resp = ui.interact(rect, ui.scope_id().with(("tab-menu", tab_id)), Sense::hover());
        resp.context_menu(|ui| {
            menu_item(ui, acts, "Close", "Ctrl+W", Action::CloseTab(i));
            menu_item(ui, acts, "Close others", "", Action::CloseOthers(i));
            menu_item(ui, acts, "Close tabs to the right", "", Action::CloseToRight(i));
            menu_item(ui, acts, "Close saved tabs", "", Action::CloseSaved);
            if has_path {
                ui.separator();
                menu_item(ui, acts, "Copy full path", "", Action::CopyPath(i));
                menu_item(ui, acts, "Open containing folder", "", Action::Reveal(i));
                menu_item(ui, acts, "Rename...", "F2", Action::SelectTab(i));
            }
        });
        rect
    }

    // ---------------------------------------------------------------- status bar

    fn status_bar(&mut self, ui: &mut Ui, pal: &Palette) {
        let mut acts: Vec<Action> = Vec::new();
        let (path_text, modified, missing, enc, le, zoom, sel, caret, line_col) = {
            let t = self.tab();
            let (s, e) = (t.selection.0.min(t.selection.1), t.selection.0.max(t.selection.1));
            (
                t.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| t.untitled_name.clone()),
                t.is_modified(),
                t.missing_on_disk,
                t.encoding,
                t.line_ending,
                t.zoom,
                e - s,
                t.selection.1,
                textops::line_col(&t.text, t.selection.1),
            )
        };
        let _ = caret;
        let small = |s: String| RichText::new(s).size(12.0).color(pal.weak_text);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            ui.label(small(path_text));
            if missing {
                ui.label(RichText::new("File missing on disk").size(12.0).color(pal.modified));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Encoding picker.
                ui.menu_button(small(enc.name().to_string()), |ui| {
                    ui.menu_button("Reopen with encoding", |ui| {
                        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                            for e in TextEncoding::all() {
                                if ui.selectable_label(e == enc, e.name()).clicked() {
                                    acts.push(Action::ReloadWithEncoding(e));
                                    ui.close();
                                }
                            }
                        });
                    });
                    ui.menu_button("Save with encoding", |ui| {
                        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                            for e in TextEncoding::all() {
                                if ui.selectable_label(e == enc, e.name()).clicked() {
                                    acts.push(Action::SaveWithEncoding(e));
                                    ui.close();
                                }
                            }
                        });
                    });
                });
                // Line-ending picker.
                ui.menu_button(small(le.display().to_string()), |ui| {
                    for l in LineEnding::ALL {
                        if ui.selectable_label(l == le, l.display()).clicked() {
                            acts.push(Action::SetLineEnding(l));
                            ui.close();
                        }
                    }
                });
                if ui.add(egui::Label::new(small(format!("{}%", (zoom * 100.0).round() as i32))).sense(Sense::click())).on_hover_text("Click to reset zoom").clicked() {
                    acts.push(Action::ZoomReset);
                }
                let mut pos = format!("Ln {}, Col {}", line_col.0, line_col.1);
                if sel > 0 {
                    pos.push_str(&format!(" ({sel} selected)"));
                }
                ui.label(small(pos));
                if modified {
                    ui.label(RichText::new("Modified").size(12.0).color(pal.modified));
                }
            });
        });
        self.actions.extend(acts);
    }

    // ---------------------------------------------------------------- find / go to

    fn find_bar(&mut self, ui: &mut Ui, pal: &Palette) {
        self.refresh_find_stats();
        let mut acts: Vec<Action> = Vec::new();
        let mut close = false;
        let mut query_changed = false;
        let mut replace_one = false;
        let mut replace_all = false;
        let query_id = Id::unique("find-query");

        Frame::new()
            .fill(pal.chrome_bg)
            .inner_margin(Margin::symmetric(8, 6))
            .stroke(Stroke::new(1.0, pal.weak_text.gamma_multiply(0.4)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let arrow = if self.find.show_replace { Icon::ChevronDown } else { Icon::ChevronRight };
                    if icon_button(ui, arrow, vec2(22.0, 24.0), "Toggle replace").clicked() {
                        self.find.show_replace = !self.find.show_replace;
                    }
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.find.opts.query)
                            .id(query_id)
                            .hint_text("Find")
                            .desired_width(240.0),
                    );
                    if self.find.focus_query {
                        resp.request_focus();
                        self.find.focus_query = false;
                    }
                    if resp.changed() {
                        query_changed = true;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        let backwards = ui.input(|i| i.modifiers.shift);
                        acts.push(if backwards { Action::FindPrev } else { Action::FindNext });
                        resp.request_focus();
                    }
                    ui.toggle_value(&mut self.find.opts.match_case, "Aa").on_hover_text("Match case");
                    ui.toggle_value(&mut self.find.opts.whole_word, "ab").on_hover_text("Whole word");
                    ui.toggle_value(&mut self.find.opts.use_regex, ".*").on_hover_text("Regular expression");
                    if icon_button(ui, Icon::Up, vec2(26.0, 24.0), "Previous (Shift+F3)").clicked() {
                        acts.push(Action::FindPrev);
                    }
                    if icon_button(ui, Icon::Down, vec2(26.0, 24.0), "Next (F3)").clicked() {
                        acts.push(Action::FindNext);
                    }
                    if let Some(err) = &self.find.error {
                        ui.label(RichText::new("Invalid pattern").color(pal.modified)).on_hover_text(err);
                    } else if let Some((total, idx)) = self.find.stats {
                        let s = match idx {
                            Some(i) => format!("{i} of {total}"),
                            None => format!("{total} found"),
                        };
                        ui.label(RichText::new(s).size(12.0).color(pal.weak_text));
                    }
                    if icon_button(ui, Icon::Close, vec2(26.0, 24.0), "Close (Esc)").clicked() {
                        close = true;
                    }
                });
                if self.find.show_replace {
                    ui.horizontal(|ui| {
                        ui.add_space(22.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.find.replacement)
                                .hint_text("Replace")
                                .desired_width(240.0),
                        );
                        if ui.button("Replace").clicked() {
                            replace_one = true;
                        }
                        if ui.button("Replace all").clicked() {
                            replace_all = true;
                        }
                    });
                }
            });

        if query_changed {
            self.find.stats_key = None;
            self.find_step(true, true);
        }
        if replace_one {
            self.replace_current();
        }
        if replace_all {
            self.replace_all();
        }
        if close {
            self.find.open = false;
            self.tab_mut().find_highlight = None;
            self.focus_editor = true;
        }
        self.actions.extend(acts);
    }

    fn goto_bar(&mut self, ui: &mut Ui) {
        let mut go = false;
        let mut close = false;
        let total = textops::line_count(&self.tab().text);
        Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("Go to line (1–{total}):"));
                let resp = ui.add(egui::TextEdit::singleline(&mut self.goto.input).desired_width(110.0).hint_text("line[:col]"));
                if self.goto.focus {
                    resp.request_focus();
                    self.goto.focus = false;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    go = true;
                }
                if ui.button("Go").clicked() {
                    go = true;
                }
                if icon_button(ui, Icon::Close, vec2(26.0, 24.0), "Close (Esc)").clicked() {
                    close = true;
                }
            });
        });
        if go {
            self.goto_line();
        }
        if close {
            self.goto.open = false;
            self.focus_editor = true;
        }
    }

    // ---------------------------------------------------------------- settings pane

    fn settings_pane(&mut self, ui: &mut Ui) {
        let before = self.settings.clone();
        ui.horizontal(|ui| {
            ui.heading("Settings");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Close, vec2(26.0, 24.0), "Close (Esc)").clicked() {
                    self.show_settings = false;
                }
            });
        });
        ui.separator();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let s = &mut self.settings;
            ui.strong("Personalization");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Theme");
                ui.selectable_value(&mut s.theme, ThemeMode::System, "System");
                ui.selectable_value(&mut s.theme, ThemeMode::Light, "Light");
                ui.selectable_value(&mut s.theme, ThemeMode::Dark, "Dark");
            });
            ui.horizontal(|ui| {
                ui.label("Accent colour");
                ui.color_edit_button_srgb(&mut s.accent);
                for (name, c) in [
                    ("Blue", [0u8, 120, 215]),
                    ("Teal", [0, 153, 153]),
                    ("Green", [16, 137, 62]),
                    ("Orange", [247, 99, 12]),
                    ("Red", [232, 17, 35]),
                    ("Purple", [136, 23, 152]),
                ] {
                    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
                    if resp.on_hover_text(name).clicked() {
                        s.accent = c;
                    }
                }
            });

            ui.add_space(12.0);
            ui.strong("Text & editor");
            ui.add_space(4.0);
            egui::ComboBox::from_label("Font")
                .selected_text(&s.font_family)
                .show_ui(ui, |ui| {
                    for f in &self.available_fonts {
                        ui.selectable_value(&mut s.font_family, f.clone(), f);
                    }
                });
            ui.horizontal(|ui| {
                ui.label("Font size");
                ui.add(egui::DragValue::new(&mut s.font_size).range(6.0..=72.0).speed(0.2));
            });
            ui.checkbox(&mut s.word_wrap, "Word wrap (new tabs)");
            ui.checkbox(&mut s.line_numbers, "Show line numbers");
            ui.checkbox(&mut s.line_highlighter, "Highlight current line");
            ui.checkbox(&mut s.smart_copy, "Smart copy/cut (whole line when nothing is selected)");
            ui.checkbox(&mut s.show_status_bar, "Show status bar");

            egui::ComboBox::from_label("Tab key inserts")
                .selected_text(match s.tab_indents {
                    -1 => "Tab character".to_string(),
                    n => format!("{n} spaces"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.tab_indents, -1, "Tab character");
                    for n in [2, 4, 8] {
                        ui.selectable_value(&mut s.tab_indents, n, format!("{n} spaces"));
                    }
                });
            egui::ComboBox::from_label("Default line ending")
                .selected_text(s.default_line_ending.display())
                .show_ui(ui, |ui| {
                    for l in LineEnding::ALL {
                        ui.selectable_value(&mut s.default_line_ending, l, l.display());
                    }
                });
            egui::ComboBox::from_label("Default encoding (new files)")
                .selected_text(s.default_encoding.name())
                .show_ui(ui, |ui| {
                    for e in TextEncoding::all() {
                        ui.selectable_value(&mut s.default_encoding, e, e.name());
                    }
                });
            egui::ComboBox::from_label("Decode opened files as")
                .selected_text(s.default_decoding.map(|e| e.name()).unwrap_or("Detect automatically"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.default_decoding, None, "Detect automatically");
                    for e in TextEncoding::all() {
                        ui.selectable_value(&mut s.default_decoding, Some(e), e.name());
                    }
                });
            egui::ComboBox::from_label("Search engine (Ctrl+E)")
                .selected_text(s.search_engine.name())
                .show_ui(ui, |ui| {
                    for e in SearchEngine::ALL {
                        ui.selectable_value(&mut s.search_engine, e, e.name());
                    }
                });
            if s.search_engine == SearchEngine::Custom {
                ui.add(egui::TextEdit::singleline(&mut s.custom_search_url).desired_width(f32::INFINITY));
                ui.label(RichText::new("Use {0} where the search text goes.").small().weak());
            }

            ui.add_space(12.0);
            ui.strong("Advanced");
            ui.add_space(4.0);
            ui.checkbox(&mut s.session_backup, "Restore unsaved tabs when reopening");
            ui.checkbox(&mut s.exit_when_last_tab_closed, "Exit when the last tab is closed");

            ui.add_space(12.0);
            ui.strong("Portable mode");
            ui.label(
                RichText::new(
                    "Settings are stored in the folder below. Create a folder named \"Notepads-data\" next to \
                     Notepads.exe to keep settings and sessions beside the program (e.g. on a USB stick).",
                )
                .small()
                .weak(),
            );
            ui.label(RichText::new(crate::settings::data_dir().display().to_string()).small().monospace());
            ui.add_space(12.0);
            if ui.button("About Notepads").clicked() {
                self.actions.push(Action::About);
            }
        });

        if self.settings != before {
            self.settings_dirty = true;
            if self.settings.word_wrap != before.word_wrap {
                let w = self.settings.word_wrap;
                for t in &mut self.tabs {
                    t.wrap = w;
                }
            }
        }
    }

    // ---------------------------------------------------------------- dialogs & toast

    fn overlays(&mut self, ctx: &egui::Context) {
        let mut acts: Vec<Action> = Vec::new();
        if let Some(dialog) = &mut self.dialog {
            match dialog {
                Dialog::ConfirmCloseTab { tab_id } => {
                    let id = *tab_id;
                    let name = self.tabs.iter().find(|t| t.id == id).map(|t| t.title()).unwrap_or_default();
                    egui::Modal::new(Id::unique("dlg-close")).show(ctx, |ui| {
                        ui.set_width(380.0);
                        ui.heading("Save changes?");
                        ui.add_space(6.0);
                        ui.label(format!("Do you want to save the changes you made to \"{name}\"?"));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Save").clicked() {
                                acts.push(Action::SaveAndCloseTab(id));
                            }
                            if ui.button("Don't save").clicked() {
                                acts.push(Action::DiscardAndCloseTab(id));
                            }
                            if ui.button("Cancel").clicked() {
                                acts.push(Action::CloseDialog);
                            }
                        });
                    });
                }
                Dialog::ConfirmExit => {
                    let n = self.tabs.iter().filter(|t| t.is_modified()).count();
                    egui::Modal::new(Id::unique("dlg-exit")).show(ctx, |ui| {
                        ui.set_width(380.0);
                        ui.heading("Unsaved changes");
                        ui.add_space(6.0);
                        ui.label(format!("{n} document(s) have unsaved changes. Save them before exiting?"));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Save all and exit").clicked() {
                                acts.push(Action::SaveAllAndExit);
                            }
                            if ui.button("Exit without saving").clicked() {
                                acts.push(Action::DiscardAndExit);
                            }
                            if ui.button("Cancel").clicked() {
                                acts.push(Action::CloseDialog);
                            }
                        });
                    });
                }
                Dialog::ConfirmReload { tab_id } => {
                    let id = *tab_id;
                    egui::Modal::new(Id::unique("dlg-reload")).show(ctx, |ui| {
                        ui.set_width(380.0);
                        ui.heading("Reload from disk?");
                        ui.add_space(6.0);
                        ui.label("Your unsaved changes in this document will be lost.");
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Reload").clicked() {
                                acts.push(Action::ConfirmReload(id));
                            }
                            if ui.button("Cancel").clicked() {
                                acts.push(Action::CloseDialog);
                            }
                        });
                    });
                }
                Dialog::Rename { tab_id, input, error } => {
                    let id = *tab_id;
                    egui::Modal::new(Id::unique("dlg-rename")).show(ctx, |ui| {
                        ui.set_width(380.0);
                        ui.heading("Rename file");
                        ui.add_space(6.0);
                        let resp = ui.add(egui::TextEdit::singleline(input).desired_width(f32::INFINITY));
                        if !resp.has_focus() && !resp.lost_focus() {
                            resp.request_focus();
                        }
                        if let Some(e) = error {
                            ui.colored_label(Color32::from_rgb(220, 60, 40), e.as_str());
                        }
                        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Rename").clicked() || enter {
                                acts.push(Action::ConfirmRename(id, input.clone()));
                            }
                            if ui.button("Cancel").clicked() {
                                acts.push(Action::CloseDialog);
                            }
                        });
                    });
                }
                Dialog::About => {
                    egui::Modal::new(Id::unique("dlg-about")).show(ctx, |ui| {
                        ui.set_width(460.0);
                        ui.heading("Notepads");
                        ui.label(format!("Rust port, version {}", env!("CARGO_PKG_VERSION")));
                        ui.add_space(6.0);
                        ui.label("A modern, lightweight text editor with a minimalist design.");
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Based on Notepads 1.5.6.0 by Jackie (Jiaqi) Liu (MIT License). \
                                 This is an independent reimplementation in Rust.",
                            )
                            .small()
                            .weak(),
                        );
                        ui.add_space(8.0);
                        egui::CollapsingHeader::new("Keyboard shortcuts").show(ui, |ui| {
                            for (k, d) in SHORTCUTS {
                                ui.horizontal(|ui| {
                                    ui.monospace(format!("{k:<18}"));
                                    ui.label(*d);
                                });
                            }
                        });
                        ui.add_space(10.0);
                        if ui.button("Close").clicked() {
                            acts.push(Action::CloseDialog);
                        }
                    });
                }
            }
        }
        self.actions.extend(acts);

        // Toast notification.
        if let Some(t) = &self.toast {
            if Instant::now() >= t.until {
                self.toast = None;
            } else {
                let msg = t.msg.clone();
                egui::Area::new(Id::unique("toast"))
                    .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -44.0))
                    .order(egui::Order::Tooltip)
                    .interactable(false)
                    .show(ctx, |ui| {
                        Frame::popup(ui.style()).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
                            ui.label(msg);
                        });
                    });
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
    }

    fn housekeeping(&mut self, ctx: &egui::Context) {
        // Settings are written once the user lets go of the mouse (not on every drag tick).
        if self.settings_dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.settings.save();
            self.settings_dirty = false;
        }

        if self.session_dirty {
            if self.last_session_save.elapsed() >= crate::app::AUTO_SAVE_SESSION_EVERY {
                self.save_session_now();
            } else {
                ctx.request_repaint_after(crate::app::AUTO_SAVE_SESSION_EVERY);
            }
        }

        if ctx.input(|i| i.focused) {
            self.check_disk_changes();
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}

use eframe::egui::Id;

const SHORTCUTS: &[(&str, &str)] = &[
    ("Ctrl+N / Ctrl+T", "New tab"),
    ("Ctrl+Shift+N", "New window"),
    ("Ctrl+O / Ctrl+S", "Open / Save"),
    ("Ctrl+Shift+S", "Save as"),
    ("Ctrl+W", "Close tab"),
    ("Ctrl+(Shift)+Tab", "Switch tabs"),
    ("Ctrl+1 … 9", "Go to tab"),
    ("Ctrl+F / Ctrl+H", "Find / Replace"),
    ("F3 / Shift+F3", "Find next / previous"),
    ("Ctrl+G", "Go to line"),
    ("Ctrl+D", "Duplicate line or selection"),
    ("Ctrl+J", "Join lines"),
    ("Alt+Up / Alt+Down", "Move lines"),
    ("Tab / Shift+Tab", "Indent / outdent"),
    ("Ctrl+E", "Search selection in web"),
    ("F5", "Insert date and time"),
    ("Alt+Z", "Toggle word wrap"),
    ("Alt+P", "Toggle Markdown preview"),
    ("Alt+D", "Toggle diff viewer"),
    ("Ctrl + / - / 0", "Zoom in / out / reset"),
    ("Ctrl+Shift+R", "Reload from disk"),
    ("F2", "Rename file"),
    ("F1", "Settings"),
    ("F11", "Full screen"),
];

fn menu_item(ui: &mut Ui, acts: &mut Vec<Action>, label: &str, shortcut: &str, action: Action) {
    let mut b = Button::new(label);
    if !shortcut.is_empty() {
        b = b.shortcut_text(shortcut);
    }
    if ui.add(b).clicked() {
        acts.push(action);
        ui.close();
    }
}

fn menu_toggle(ui: &mut Ui, acts: &mut Vec<Action>, label: &str, shortcut: &str, checked: bool, action: Action) {
    let mut b = Button::selectable(checked, label);
    if !shortcut.is_empty() {
        b = b.shortcut_text(shortcut);
    }
    if ui.add(b).clicked() {
        acts.push(action);
        ui.close();
    }
}
