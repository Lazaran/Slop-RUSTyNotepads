//! The text editor area: text widget, line numbers, line highlighter, editing shortcuts,
//! Markdown preview and the side-by-side diff viewer.

use crate::app::{Action, DiffCache, NotepadsApp};
use crate::diff::{self, Kind};
use crate::fonts;
use crate::textops;
use crate::theme::Palette;
use eframe::egui::{
    self, text::CCursorRange, text::LayoutJob, Align2, Color32, Event, FontId, Id, Key, Modifiers, Pos2, Rect,
    ScrollArea, Sense, Shape, TextFormat, Ui, vec2,
};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::text::CCursor;

pub fn editor_id(tab_id: u64) -> Id {
    Id::unique(("editor", tab_id))
}

fn consume(ctx: &egui::Context, m: Modifiers, k: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(m, k))
}

/// Screen rectangles covering the character range `[a, b)` of a laid-out galley.
fn range_rects(galley: &egui::Galley, origin: Pos2, a: usize, b: usize) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for pr in &galley.rows {
        let count = pr.char_count_excluding_newline().0;
        let full = count + usize::from(pr.ends_with_newline);
        let (s, e) = (a.max(offset), b.min(offset + count));
        let row_rect = pr.rect();
        if s < e {
            let x0 = pr.x_offset((s - offset).into());
            let x1 = pr.x_offset((e - offset).into());
            out.push(Rect::from_min_max(
                Pos2::new(origin.x + row_rect.left() + x0, origin.y + row_rect.top()),
                Pos2::new(origin.x + row_rect.left() + x1, origin.y + row_rect.bottom()),
            ));
        } else if a <= offset + count && b > offset + count && pr.ends_with_newline {
            // The selection includes this row's newline: draw a small stub.
            let x = pr.x_offset(count.into());
            out.push(Rect::from_min_size(
                Pos2::new(origin.x + row_rect.left() + x, origin.y + row_rect.top()),
                vec2(6.0, row_rect.height()),
            ));
        }
        offset += full;
        if offset >= b {
            break;
        }
    }
    out
}

impl NotepadsApp {
    /// Editing shortcuts that must run *before* the text widget sees the key press.
    fn editor_key_commands(&mut self, ctx: &egui::Context) {
        // If characters were typed in this same frame the cached selection is stale, so let the
        // widget handle the key itself (Tab then inserts a tab character via `lock_focus`).
        let typing_pending = ctx.input(|i| {
            i.events.iter().any(|e| matches!(e, Event::Text(_) | Event::Paste(_) | Event::Ime(_)))
        });

        let unit = self.settings.indent_unit();
        let tab_size = self.settings.tab_size();

        if !typing_pending {
            if consume(ctx, Modifiers::SHIFT, Key::Tab) {
                self.apply_edit(|t, s, e| textops::outdent(t, s, e, tab_size));
            } else if consume(ctx, Modifiers::NONE, Key::Tab) {
                self.apply_edit(|t, s, e| Some(textops::indent(t, s, e, &unit)));
            }
            if consume(ctx, Modifiers::NONE, Key::Enter) {
                self.apply_edit(|t, s, e| Some(textops::enter_with_indent(t, s, e)));
            }
        }
        if consume(ctx, Modifiers::COMMAND, Key::D) {
            self.apply_edit(|t, s, e| Some(textops::duplicate(t, s, e)));
        }
        if consume(ctx, Modifiers::COMMAND, Key::J) {
            self.apply_edit(|t, s, e| textops::join_lines(t, s, e));
        }
        if consume(ctx, Modifiers::ALT, Key::ArrowUp) {
            self.apply_edit(|t, s, e| textops::move_lines(t, s, e, true));
        }
        if consume(ctx, Modifiers::ALT, Key::ArrowDown) {
            self.apply_edit(|t, s, e| textops::move_lines(t, s, e, false));
        }

        // "Smart copy": Ctrl+C / Ctrl+X with nothing selected acts on the current line.
        if self.settings.smart_copy {
            let tab = self.tab();
            let caret = tab.selection.1;
            if tab.selection.0 == tab.selection.1 {
                let (copy, cut) = ctx.input(|i| {
                    (
                        i.events.iter().any(|e| matches!(e, Event::Copy)),
                        i.events.iter().any(|e| matches!(e, Event::Cut)),
                    )
                });
                if copy || cut {
                    let line = textops::current_line_with_newline(&tab.text, caret);
                    ctx.copy_text(line);
                    if cut {
                        self.apply_edit(|t, s, _| Some(textops::delete_line(t, s)));
                    }
                }
            }
        }
    }

    pub fn show_editor(&mut self, ui: &mut Ui, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let idx = self.selected;
        let tab_id = self.tabs[idx].id;
        let id = editor_id(tab_id);

        if ctx.memory(|m| m.has_focus(id)) {
            self.editor_key_commands(&ctx);
        }

        let font_size = (self.settings.font_size * self.tabs[idx].zoom).clamp(4.0, 400.0);
        let font_id = FontId::new(font_size, fonts::editor_family());
        let wrap = self.tabs[idx].wrap;
        let show_numbers = self.settings.line_numbers;
        let highlight_line = self.settings.line_highlighter;
        let line_hl = pal.line_highlight;
        let find_hl_color = pal.find_highlight;
        let text_color = pal.text;
        let weak = pal.weak_text;

        // Apply a selection requested by commands (find, go to, edits...).
        let tab = &mut self.tabs[idx];
        if let Some((a, b)) = tab.pending_selection.take() {
            let mut st = TextEditState::load(&ctx, id).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
            st.store(&ctx, id);
        }
        if self.focus_editor {
            ctx.memory_mut(|m| m.request_focus(id));
            self.focus_editor = false;
        }

        let tab = &mut self.tabs[idx];
        let total_lines = textops::line_count(&tab.text);
        let digits = total_lines.to_string().len().max(3);
        let digit_w = ui.fonts_mut(|f| f.glyph_width(&font_id, '0'));
        let gutter_w = if show_numbers { digit_w * digits as f32 + 18.0 } else { 4.0 };
        let avail = ui.available_size();
        let find_hl = tab.find_highlight;
        let scroll_to = tab.scroll_to_cursor;
        let mut zoom_factor = 1.0f32;

        struct Outcome {
            changed: bool,
            cursor: Option<(usize, usize)>,
            hovered: bool,
            menu: Vec<Action>,
            select_all: bool,
        }
        let mut outcome = Outcome { changed: false, cursor: None, hovered: false, menu: Vec::new(), select_all: false };

        ScrollArea::vertical()
            .id_salt(("editor-scroll", tab_id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.horizontal_top(|ui| {
                    let gutter_left = ui.cursor().min.x;
                    ui.add_space(gutter_w);
                    let text_viewport_w = (avail.x - gutter_w).max(50.0);

                    let mut add_editor = |ui: &mut Ui| -> egui::text_edit::TextEditOutput {
                        let slot = ui.painter().add(Shape::Noop);
                        let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                            let job = LayoutJob::simple(
                                buf.as_str().to_owned(),
                                font_id.clone(),
                                text_color,
                                if wrap { wrap_width } else { f32::INFINITY },
                            );
                            ui.fonts_mut(|f| f.layout_job(job))
                        };
                        let mut te = egui::TextEdit::multiline(&mut tab.text)
                            .id(id)
                            .font(font_id.clone())
                            .frame(egui::Frame::NONE)
                            .lock_focus(true)
                            .layouter(&mut layouter)
                            .min_size(vec2(text_viewport_w, avail.y));
                        if wrap {
                            te = te.desired_width(f32::INFINITY);
                        }
                        let out = te.show(ui);

                        let origin = out.galley_pos;
                        if highlight_line {
                            if let Some(cr) = out.cursor_range {
                                if cr.is_empty() {
                                    let r = out.galley.pos_from_cursor(cr.primary);
                                    let clip = ui.clip_rect();
                                    let rect = Rect::from_min_max(
                                        Pos2::new(clip.left(), origin.y + r.top()),
                                        Pos2::new(clip.right(), origin.y + r.bottom()),
                                    );
                                    ui.painter().set(slot, Shape::rect_filled(rect, 0.0, line_hl));
                                }
                            }
                        }
                        if let Some((a, b)) = find_hl {
                            for rect in range_rects(&out.galley, origin, a, b) {
                                ui.painter().rect_filled(rect, 2.0, find_hl_color);
                            }
                        }
                        out
                    };

                    let out = if wrap {
                        add_editor(ui)
                    } else {
                        ScrollArea::horizontal()
                            .id_salt(("editor-hscroll", tab_id))
                            .auto_shrink([false, true])
                            .show(ui, |ui| add_editor(ui))
                            .inner
                    };

                    // Line-number gutter.
                    if show_numbers {
                        let clip = ui.clip_rect();
                        let right = gutter_left + gutter_w - 10.0;
                        let caret_y = out.cursor_range.map(|cr| {
                            let r = out.galley.pos_from_cursor(cr.primary);
                            out.galley_pos.y + r.center().y
                        });
                        let painter = ui.painter().with_clip_rect(Rect::from_min_max(
                            Pos2::new(gutter_left, clip.top()),
                            Pos2::new(gutter_left + gutter_w, clip.bottom()),
                        ));
                        let mut line_no = 0usize;
                        let mut starts_line = true;
                        for pr in &out.galley.rows {
                            if starts_line {
                                line_no += 1;
                                let y = out.galley_pos.y + pr.pos.y;
                                let h = pr.rect().height();
                                if y + h >= clip.top() && y <= clip.bottom() {
                                    let is_caret = caret_y.is_some_and(|cy| cy >= y && cy <= y + h);
                                    painter.text(
                                        Pos2::new(right, y),
                                        Align2::RIGHT_TOP,
                                        line_no.to_string(),
                                        font_id.clone(),
                                        if is_caret { text_color } else { weak },
                                    );
                                }
                            }
                            starts_line = pr.ends_with_newline;
                            if out.galley_pos.y + pr.pos.y > clip.bottom() {
                                break;
                            }
                        }
                    }

                    // Keep the caret in view after programmatic moves (find, go to line, edits).
                    if scroll_to {
                        if let Some(cr) = out.cursor_range {
                            let r = out.galley.pos_from_cursor(cr.primary).translate(out.galley_pos.to_vec2());
                            ui.scroll_to_rect(r.expand2(vec2(40.0, 24.0)), Some(egui::Align::Center));
                        }
                    }

                    outcome.changed = out.response.changed();
                    outcome.cursor = out.cursor_range.map(|cr| (cr.secondary.index.0, cr.primary.index.0));
                    outcome.hovered = out.response.hovered();

                    // Right-click menu.
                    let resp = out.response.clone();
                    resp.context_menu(|ui| {
                        if ui.button("Cut").clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestCut);
                            ui.close();
                        }
                        if ui.button("Copy").clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestCopy);
                            ui.close();
                        }
                        if ui.button("Paste").clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                            ui.close();
                        }
                        if ui.button("Select All").clicked() {
                            outcome.select_all = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.add(egui::Button::new("Word Wrap").shortcut_text("Alt+Z")).clicked() {
                            outcome.menu.push(Action::ToggleWrap);
                            ui.close();
                        }
                        if ui.add(egui::Button::new("Search in web").shortcut_text("Ctrl+E")).clicked() {
                            outcome.menu.push(Action::WebSearch);
                            ui.close();
                        }
                        if ui.add(egui::Button::new("Toggle Preview").shortcut_text("Alt+P")).clicked() {
                            outcome.menu.push(Action::TogglePreview);
                            ui.close();
                        }
                        if ui.add(egui::Button::new("Show Changes (Diff)").shortcut_text("Alt+D")).clicked() {
                            outcome.menu.push(Action::ToggleDiff);
                            ui.close();
                        }
                    });

                    if outcome.hovered {
                        zoom_factor = ui.ctx().input(|i| i.zoom_delta());
                    }
                });
            });

        // Fold results back into the tab.
        let tab = &mut self.tabs[idx];
        tab.scroll_to_cursor = false;
        if let Some(sel) = outcome.cursor {
            tab.selection = sel;
        }
        if outcome.select_all {
            let n = tab.text.chars().count();
            tab.pending_selection = Some((0, n));
            ctx.request_repaint();
        }
        if outcome.changed {
            tab.edit_gen += 1;
            tab.find_highlight = None;
            let text_for_scan = if tab.text.len() < 4_000_000 { Some(tab.text.clone()) } else { None };
            if let Some(t) = text_for_scan {
                self.font_scripts_check(&t);
            }
            self.mark_session_dirty();
        } else if let (Some((a, b)), Some(sel)) = (self.tabs[idx].find_highlight, outcome.cursor) {
            // The user moved the caret elsewhere: drop the find highlight.
            if (sel.0.min(sel.1), sel.0.max(sel.1)) != (a, b) && !self.find.open {
                self.tabs[idx].find_highlight = None;
            }
        }
        if (zoom_factor - 1.0).abs() > f32::EPSILON {
            let t = &mut self.tabs[idx];
            t.zoom = (t.zoom * zoom_factor).clamp(0.25, 8.0);
        }
        self.actions.extend(outcome.menu);
    }

    pub fn show_preview(&mut self, ui: &mut Ui) {
        let idx = self.selected;
        ScrollArea::vertical().id_salt("md-preview").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(6.0);
            egui_commonmark::CommonMarkViewer::new().show(ui, &mut self.md_cache, &self.tabs[idx].text);
        });
    }

    /// Full-width "Before your changes / After your changes" viewer.
    pub fn show_diff(&mut self, ui: &mut Ui, pal: &Palette) {
        let idx = self.selected;
        let tab = &self.tabs[idx];
        let stale = match &self.diff_cache {
            Some(c) => c.tab_id != tab.id || c.generation != tab.edit_gen || c.original_len != tab.original.len(),
            None => true,
        };
        if stale {
            let rows = diff::side_by_side(&tab.original, &tab.text);
            self.diff_cache = Some(DiffCache {
                tab_id: tab.id,
                generation: tab.edit_gen,
                original_len: tab.original.len(),
                rows,
            });
        }
        let rows = &self.diff_cache.as_ref().unwrap().rows;

        let font_id = FontId::new(self.settings.font_size * tab.zoom, fonts::editor_family());
        let row_h = ui.fonts_mut(|f| f.row_height(&font_id)) + 2.0;
        let dark = ui.visuals().dark_mode;

        let (del_bg, ins_bg, mod_bg, filler_bg, changed_bg) = if dark {
            (
                Color32::from_rgba_unmultiplied(255, 69, 0, 150),
                Color32::from_rgba_unmultiplied(144, 238, 144, 150),
                Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                Color32::from_rgba_unmultiplied(128, 128, 128, 110),
                Color32::from_rgba_unmultiplied(255, 255, 0, 220),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(255, 120, 80, 150),
                Color32::from_rgba_unmultiplied(120, 220, 120, 150),
                Color32::from_rgba_unmultiplied(0, 0, 0, 14),
                Color32::from_rgba_unmultiplied(128, 128, 128, 90),
                Color32::from_rgba_unmultiplied(255, 230, 0, 230),
            )
        };

        let mut close = false;
        ui.horizontal(|ui| {
            if crate::view::icon_button(ui, crate::view::Icon::Close, vec2(26.0, 22.0), "Close diff viewer (Alt+D)").clicked() {
                close = true;
            }
            let w = (ui.available_width() / 2.0).max(10.0);
            ui.add_sized([w - 16.0, 20.0], egui::Label::new(egui::RichText::new("Before your changes").italics()));
            ui.add_sized([w - 16.0, 20.0], egui::Label::new(egui::RichText::new("After your changes").italics()));
        });
        ui.separator();

        if rows.iter().all(|r| r.kind == Kind::Equal) {
            ui.add_space(8.0);
            ui.label("No changes since the file was last saved.");
        }

        let text_color = pal.text;
        ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, rows.len(), |ui, range| {
            for i in range {
                let row = &rows[i];
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                let mid = rect.center().x;
                let left_rect = Rect::from_min_max(rect.min, Pos2::new(mid - 1.0, rect.max.y));
                let right_rect = Rect::from_min_max(Pos2::new(mid + 1.0, rect.min.y), rect.max);

                for (side, half, is_left) in [(&row.left, left_rect, true), (&row.right, right_rect, false)] {
                    let painter = ui.painter_at(half);
                    let bg = match (row.kind, side.is_some(), is_left) {
                        (Kind::Equal, _, _) => None,
                        (Kind::Modified, _, _) => Some(mod_bg),
                        (Kind::Deleted, true, true) => Some(del_bg),
                        (Kind::Inserted, true, false) => Some(ins_bg),
                        (_, false, _) => Some(filler_bg),
                        _ => None,
                    };
                    if let Some(c) = bg {
                        painter.rect_filled(half, 0.0, c);
                    }
                    if let Some(s) = side {
                        let mut job = LayoutJob::default();
                        for p in &s.pieces {
                            let mut fmt = TextFormat::simple(font_id.clone(), text_color);
                            if p.changed {
                                fmt.background = changed_bg;
                                fmt.color = Color32::BLACK;
                            }
                            job.append(&p.text, 0.0, fmt);
                        }
                        job.wrap.max_width = f32::INFINITY;
                        let galley = ui.fonts_mut(|f| f.layout_job(job));
                        painter.galley(Pos2::new(half.left() + 4.0, half.top() + 1.0), galley, text_color);
                    }
                }
                ui.painter().vline(mid, rect.y_range(), egui::Stroke::new(1.0, pal.weak_text.gamma_multiply(0.5)));
            }
        });

        if close {
            self.tabs[idx].show_diff = false;
        }
    }
}
