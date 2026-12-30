//! Application state and behaviour (everything except drawing; see `view.rs`).

use crate::encoding::TextEncoding;
use crate::line_ending::LineEnding;
use crate::search::{self, SearchOpts};
use crate::session::{Session, SessionLock, SessionTab};
use crate::settings::Settings;
use crate::tab::Tab;
use crate::textops::{self, Edit};
use crate::{diff, fonts, theme, util};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Things the UI asks the app to do. UI code only *queues* these, which keeps borrows simple.
#[derive(Clone, Debug)]
pub enum Action {
    NewTab,
    NewWindow,
    Open,
    OpenRecent(String),
    Save,
    SaveAs,
    SaveAll,
    Reload,
    ReloadWithEncoding(TextEncoding),
    SaveWithEncoding(TextEncoding),
    SetLineEnding(LineEnding),
    CloseTab(usize),
    CloseOthers(usize),
    CloseToRight(usize),
    CloseSaved,
    SelectTab(usize),
    NextTab,
    PrevTab,
    MoveTab { from: usize, to: usize },
    Rename,
    CopyPath(usize),
    Reveal(usize),
    Find { replace: bool },
    FindNext,
    FindPrev,
    Goto,
    WebSearch,
    InsertDateTime,
    ToggleWrap,
    TogglePreview,
    ToggleDiff,
    ToggleSettings,
    ToggleFullScreen,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    About,
    Exit,
    // Dialog answers
    SaveAndCloseTab(u64),
    DiscardAndCloseTab(u64),
    SaveAllAndExit,
    DiscardAndExit,
    ConfirmReload(u64),
    ConfirmRename(u64, String),
    CloseDialog,
}

pub enum Dialog {
    ConfirmCloseTab { tab_id: u64 },
    ConfirmExit,
    ConfirmReload { tab_id: u64 },
    Rename { tab_id: u64, input: String, error: Option<String> },
    About,
}

pub struct Toast {
    pub msg: String,
    pub until: Instant,
}

#[derive(Default)]
pub struct FindState {
    pub open: bool,
    pub show_replace: bool,
    pub opts: SearchOpts,
    pub replacement: String,
    pub focus_query: bool,
    pub error: Option<String>,
    /// (total matches, 1-based index of the current one)
    pub stats: Option<(usize, Option<usize>)>,
    pub stats_key: Option<(u64, u64, SearchOpts, (usize, usize))>,
}

#[derive(Default)]
pub struct GotoState {
    pub open: bool,
    pub input: String,
    pub focus: bool,
}

pub struct DiffCache {
    pub tab_id: u64,
    pub generation: u64,
    pub original_len: usize,
    pub rows: Vec<diff::Row>,
}

pub struct NotepadsApp {
    pub settings: Settings,
    pub settings_dirty: bool,
    pub tabs: Vec<Tab>,
    pub selected: usize,
    pub next_tab_id: u64,
    pub actions: Vec<Action>,
    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub find: FindState,
    pub goto: GotoState,
    pub show_settings: bool,
    pub md_cache: egui_commonmark::CommonMarkCache,
    pub diff_cache: Option<DiffCache>,
    pub focus_editor: bool,
    pub full_screen: bool,
    pub allow_close: bool,
    pub session_lock: Option<SessionLock>,
    pub session_dirty: bool,
    pub last_session_save: Instant,
    pub last_disk_check: Instant,
    pub font_scripts: u32,
    pub applied_font: String,
    pub applied_theme: (crate::settings::ThemeMode, [u8; 3]),
    pub last_title: String,
    pub tab_rects: Vec<egui::Rect>,
    pub available_fonts: Vec<String>,
    pub is_dark: bool,
}

pub const AUTO_SAVE_SESSION_EVERY: Duration = Duration::from_secs(2);

impl NotepadsApp {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<PathBuf>, use_session: bool) -> Self {
        let mut settings = Settings::load();
        let available_fonts = fonts::available_editor_fonts();
        // Fall back to the built-in font when the saved choice isn't installed on this machine.
        if !available_fonts.contains(&settings.font_family) {
            settings.font_family = fonts::BUILTIN_FONT.to_string();
        }

        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        fonts::apply(&cc.egui_ctx, &settings.font_family, 0);
        theme::apply(&cc.egui_ctx, &settings);

        let session_lock = if use_session { SessionLock::try_acquire() } else { None };

        let mut app = NotepadsApp {
            applied_font: settings.font_family.clone(),
            applied_theme: (settings.theme, settings.accent),
            settings,
            settings_dirty: false,
            tabs: Vec::new(),
            selected: 0,
            next_tab_id: 1,
            actions: Vec::new(),
            dialog: None,
            toast: None,
            find: FindState::default(),
            goto: GotoState::default(),
            show_settings: false,
            md_cache: egui_commonmark::CommonMarkCache::default(),
            diff_cache: None,
            focus_editor: true,
            full_screen: false,
            allow_close: false,
            session_lock,
            session_dirty: false,
            last_session_save: Instant::now(),
            last_disk_check: Instant::now(),
            font_scripts: 0,
            last_title: String::new(),
            tab_rects: Vec::new(),
            available_fonts,
            is_dark: true,
        };

        if app.session_backup_active() {
            if let Some(session) = Session::load() {
                app.restore_session(session);
            }
        }
        for p in args {
            app.open_path(&p, true);
        }
        if app.tabs.is_empty() {
            app.new_tab();
        }
        app
    }

    // ------------------------------------------------------------------ helpers

    pub fn session_backup_active(&self) -> bool {
        self.settings.session_backup && self.session_lock.is_some()
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.selected]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.selected]
    }

    pub fn tab_index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some(Toast { msg: msg.into(), until: Instant::now() + Duration::from_secs(5) });
    }

    pub fn queue(&mut self, a: Action) {
        self.actions.push(a);
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        id
    }

    fn new_untitled_name(&self) -> String {
        let mut n = 1;
        loop {
            let name = if n == 1 { "Untitled.txt".to_string() } else { format!("Untitled ({n}).txt") };
            if !self.tabs.iter().any(|t| t.path.is_none() && t.untitled_name == name) {
                return name;
            }
            n += 1;
        }
    }

    pub fn mark_session_dirty(&mut self) {
        self.session_dirty = true;
    }

    // ------------------------------------------------------------------ tabs

    pub fn new_tab(&mut self) {
        let id = self.alloc_id();
        let name = self.new_untitled_name();
        let tab = Tab::new_untitled(
            id,
            &name,
            self.settings.default_encoding,
            self.settings.default_line_ending,
            self.settings.word_wrap,
        );
        self.tabs.push(tab);
        self.select(self.tabs.len() - 1);
    }

    pub fn select(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.selected = idx;
            self.focus_editor = true;
            self.find.stats_key = None;
            self.mark_session_dirty();
        }
    }

    /// Open `path` (or switch to it if already open). Returns true on success.
    pub fn open_path(&mut self, path: &Path, from_cli: bool) -> bool {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
        };
        if let Some(i) = self.tabs.iter().position(|t| t.path.as_deref() == Some(abs.as_path())) {
            self.select(i);
            return true;
        }

        if !abs.exists() {
            if from_cli {
                // `notepads newfile.txt`: start an empty document bound to that name.
                let id = self.alloc_id();
                let mut tab = Tab::new_untitled(
                    id,
                    "",
                    self.settings.default_encoding,
                    self.settings.default_line_ending,
                    self.settings.word_wrap,
                );
                tab.path = Some(abs);
                tab.missing_on_disk = true;
                self.push_tab_replacing_blank(tab);
                return true;
            }
            self.notify(format!("File not found: {}", abs.display()));
            return false;
        }
        if abs.is_dir() {
            self.notify("That is a folder, not a file");
            return false;
        }

        let id = self.alloc_id();
        match Tab::open(
            id,
            &abs,
            self.settings.default_decoding,
            self.settings.default_line_ending,
            self.settings.word_wrap,
        ) {
            Ok((mut tab, had_errors)) => {
                self.append_log_entry_if_needed(&mut tab);
                self.settings.push_recent(&abs.to_string_lossy());
                self.settings_dirty = true;
                self.push_tab_replacing_blank(tab);
                if had_errors {
                    self.notify("Some bytes are invalid in the detected encoding. Try Encoding > Reopen with Encoding.");
                }
                true
            }
            Err(e) => {
                self.notify(format!("Couldn't open {}: {e}", util::file_name_of(&abs)));
                false
            }
        }
    }

    /// Classic Notepad feature: a file starting with `.LOG` gets a timestamp line appended.
    fn append_log_entry_if_needed(&self, tab: &mut Tab) {
        if tab.text.starts_with(".LOG") {
            let mut t = tab.text.clone();
            if !t.ends_with('\n') {
                t.push('\n');
            }
            t.push_str(&util::log_entry_string());
            t.push('\n');
            tab.text = t;
            tab.selection = (tab.text.chars().count(), tab.text.chars().count());
            tab.pending_selection = Some(tab.selection);
            tab.scroll_to_cursor = true;
        }
    }

    /// Replaces a lone, empty, unmodified "Untitled" tab instead of leaving it around.
    fn push_tab_replacing_blank(&mut self, tab: Tab) {
        if self.tabs.len() == 1 {
            let t = &self.tabs[0];
            if t.path.is_none() && t.text.is_empty() && !t.is_modified() {
                self.tabs.clear();
            }
        }
        self.font_scripts_check(&tab.text);
        self.tabs.push(tab);
        let last = self.tabs.len() - 1;
        self.select(last);
    }

    pub fn font_scripts_check(&mut self, text: &str) {
        let found = fonts::scripts_in(text);
        if found & !self.font_scripts != 0 {
            self.font_scripts |= found;
            self.applied_font.clear(); // forces a font rebuild next frame
        }
    }

    pub fn open_dialog(&mut self) {
        let mut dlg = rfd::FileDialog::new().set_title("Open");
        if let Some(dir) = self.tab().path.as_ref().and_then(|p| p.parent()) {
            dlg = dlg.set_directory(dir);
        }
        if let Some(files) = dlg.pick_files() {
            for f in files {
                self.open_path(&f, false);
            }
        }
    }

    /// Save a tab. Returns true when the document is now safely on disk.
    pub fn save_tab(&mut self, idx: usize, save_as: bool) -> bool {
        if idx >= self.tabs.len() {
            return false;
        }
        let mut target = self.tabs[idx].path.clone();
        let needs_dialog = save_as || target.is_none();
        if needs_dialog {
            let mut dlg = rfd::FileDialog::new().set_title("Save as").set_file_name(self.tabs[idx].title());
            if let Some(dir) = self.tabs[idx].path.as_ref().and_then(|p| p.parent()) {
                dlg = dlg.set_directory(dir);
            }
            target = dlg.save_file();
        }
        let Some(path) = target else { return false };
        match self.tabs[idx].save_to(&path) {
            Ok(lossy) => {
                self.settings.push_recent(&path.to_string_lossy());
                self.settings_dirty = true;
                self.mark_session_dirty();
                if lossy {
                    let enc = self.tabs[idx].encoding.name();
                    self.notify(format!("Saved, but some characters can't be represented in {enc}."));
                }
                true
            }
            Err(e) => {
                self.notify(format!("Couldn't save {}: {e}", util::file_name_of(&path)));
                false
            }
        }
    }

    pub fn save_all(&mut self) -> bool {
        let mut ok = true;
        for i in 0..self.tabs.len() {
            if self.tabs[i].is_modified() {
                ok &= self.save_tab(i, false);
            }
        }
        ok
    }

    pub fn request_close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        if self.tabs[idx].is_modified() {
            self.select(idx);
            self.dialog = Some(Dialog::ConfirmCloseTab { tab_id: self.tabs[idx].id });
        } else {
            self.close_tab_now(idx);
        }
    }

    pub fn close_tab_now(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            if self.settings.exit_when_last_tab_closed {
                self.allow_close = true;
                self.queue(Action::Exit);
            }
            self.new_tab();
            return;
        }
        if self.selected > idx || self.selected >= self.tabs.len() {
            self.selected = self.selected.saturating_sub(1).min(self.tabs.len() - 1);
        }
        self.focus_editor = true;
        self.find.stats_key = None;
        self.mark_session_dirty();
    }

    fn close_many(&mut self, ids: Vec<u64>) {
        // Close unmodified ones immediately; ask about the first modified one.
        for id in &ids {
            if let Some(i) = self.tab_index(*id) {
                if !self.tabs[i].is_modified() {
                    self.close_tab_now(i);
                }
            }
        }
        if let Some(first) = ids.iter().find_map(|id| self.tab_index(*id)) {
            self.request_close_tab(first);
        }
    }

    pub fn reload_selected(&mut self, enc: Option<TextEncoding>) {
        let default_le = self.settings.default_line_ending;
        let tab = self.tab_mut();
        match tab.reload(enc, default_le) {
            Ok(errs) => {
                let text = tab.text.clone();
                self.font_scripts_check(&text);
                self.notify(if errs { "Reloaded (some bytes are invalid in this encoding)" } else { "Reloaded from disk" });
                self.mark_session_dirty();
            }
            Err(e) => self.notify(format!("Couldn't reload: {e}")),
        }
    }

    // ------------------------------------------------------------------ session

    pub fn snapshot_session(&self) -> Session {
        let tabs = self
            .tabs
            .iter()
            .map(|t| SessionTab {
                path: t.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                title: t.untitled_name.clone(),
                encoding: t.encoding,
                line_ending: t.line_ending,
                pending_text: if t.is_modified() || t.path.is_none() { Some(t.text.clone()) } else { None },
                cursor: t.selection,
                zoom: t.zoom,
            })
            .collect();
        Session { tabs, selected: self.selected }
    }

    pub fn save_session_now(&mut self) {
        if self.session_backup_active() {
            self.snapshot_session().save();
        }
        self.session_dirty = false;
        self.last_session_save = Instant::now();
    }

    fn restore_session(&mut self, session: Session) {
        for st in session.tabs {
            let id = self.alloc_id();
            let mut tab = match &st.path {
                Some(p) if Path::new(p).is_file() => {
                    match Tab::open(
                        id,
                        Path::new(p),
                        self.settings.default_decoding,
                        self.settings.default_line_ending,
                        self.settings.word_wrap,
                    ) {
                        Ok((t, _)) => t,
                        Err(_) => continue,
                    }
                }
                Some(p) => {
                    let mut t = Tab::new_untitled(id, "", st.encoding, st.line_ending, self.settings.word_wrap);
                    t.path = Some(PathBuf::from(p));
                    t.missing_on_disk = true;
                    t
                }
                None => Tab::new_untitled(id, &st.title, st.encoding, st.line_ending, self.settings.word_wrap),
            };
            if let Some(text) = st.pending_text {
                tab.text = text;
            }
            tab.encoding = st.encoding;
            tab.line_ending = st.line_ending;
            if st.path.is_none() {
                tab.saved_encoding = st.encoding;
                tab.saved_line_ending = st.line_ending;
            }
            tab.zoom = st.zoom.clamp(0.25, 8.0);
            let len = tab.text.chars().count();
            tab.selection = (st.cursor.0.min(len), st.cursor.1.min(len));
            tab.pending_selection = Some(tab.selection);
            let sc = fonts::scripts_in(&tab.text);
            self.font_scripts |= sc;
            self.tabs.push(tab);
        }
        if !self.tabs.is_empty() {
            self.selected = session.selected.min(self.tabs.len() - 1);
        }
    }

    // ------------------------------------------------------------------ editing commands

    /// Run a pure text operation on the selected tab's selection.
    pub fn apply_edit(&mut self, f: impl FnOnce(&str, usize, usize) -> Option<Edit>) {
        let tab = self.tab_mut();
        let (s, e) = (tab.selection.0.min(tab.selection.1), tab.selection.0.max(tab.selection.1));
        if let Some(edit) = f(&tab.text, s, e) {
            tab.text = edit.text;
            tab.selection = edit.sel;
            tab.pending_selection = Some(edit.sel);
            tab.scroll_to_cursor = true;
            tab.edit_gen += 1;
            self.mark_session_dirty();
        }
    }

    pub fn insert_text(&mut self, ins: &str) {
        let ins = ins.to_string();
        self.apply_edit(|text, s, e| {
            let mut c: Vec<char> = text.chars().collect();
            let n = ins.chars().count();
            c.splice(s..e, ins.chars());
            Some(Edit { text: c.into_iter().collect(), sel: (s + n, s + n) })
        });
    }

    pub fn selected_text(&self) -> String {
        let t = self.tab();
        let (s, e) = (t.selection.0.min(t.selection.1), t.selection.0.max(t.selection.1));
        t.text.chars().skip(s).take(e - s).collect()
    }

    // ------------------------------------------------------------------ find & replace

    pub fn open_find(&mut self, replace: bool) {
        // Pre-fill from a single-line selection.
        let sel = self.selected_text();
        if !sel.is_empty() && !sel.contains('\n') && sel.chars().count() < 200 {
            self.find.opts.query = sel;
        }
        self.find.open = true;
        self.find.show_replace = replace || self.find.show_replace;
        self.find.focus_query = true;
        self.find.stats_key = None;
    }

    /// Jump to the next/previous match. `from_start` (find-as-you-type) searches from the
    /// beginning of the current selection so the current match doesn't get skipped.
    pub fn find_step(&mut self, forward: bool, from_start: bool) {
        if self.find.opts.query.is_empty() {
            self.find.error = None;
            self.tab_mut().find_highlight = None;
            return;
        }
        let re = match self.find.opts.build() {
            Ok(re) => re,
            Err(e) => {
                self.find.error = Some(e);
                return;
            }
        };
        self.find.error = None;
        let tab = self.tab_mut();
        let (s, e) = (tab.selection.0.min(tab.selection.1), tab.selection.0.max(tab.selection.1));
        let found = if forward {
            search::find_next(&tab.text, &re, if from_start { s } else { e }, true)
        } else {
            search::find_prev(&tab.text, &re, s, true)
        };
        match found {
            Some((a, b)) => {
                tab.selection = (a, b);
                tab.pending_selection = Some((a, b));
                tab.find_highlight = Some((a, b));
                tab.scroll_to_cursor = true;
            }
            None => {
                tab.find_highlight = None;
                self.notify("No matches found");
            }
        }
    }

    pub fn replace_current(&mut self) {
        let Ok(re) = self.find.opts.build() else { return };
        let regex_mode = self.find.opts.use_regex;
        let repl = self.find.replacement.clone();
        let tab = self.tab_mut();
        let (s, e) = (tab.selection.0.min(tab.selection.1), tab.selection.0.max(tab.selection.1));
        // Only replace when the selection is exactly a match.
        let is_match = search::find_next(&tab.text, &re, s, false).map(|m| m == (s, e)).unwrap_or(false);
        if is_match {
            let (new_text, caret) = search::replace_range(&tab.text, &re, s, e, &repl, regex_mode);
            tab.text = new_text;
            tab.selection = (caret, caret);
            tab.pending_selection = Some((caret, caret));
            tab.edit_gen += 1;
            self.mark_session_dirty();
        }
        self.find_step(true, false);
    }

    pub fn replace_all(&mut self) {
        let Ok(re) = self.find.opts.build() else { return };
        let regex_mode = self.find.opts.use_regex;
        let repl = self.find.replacement.clone();
        let tab = self.tab_mut();
        let (new_text, n) = search::replace_all(&tab.text, &re, &repl, regex_mode);
        if n > 0 {
            tab.text = new_text;
            tab.edit_gen += 1;
            tab.find_highlight = None;
            self.mark_session_dirty();
        }
        self.notify(if n == 0 { "No matches found".to_string() } else { format!("Replaced {n} occurrence(s)") });
    }

    /// Refresh "N of M" for the find bar when text, query or selection changed.
    pub fn refresh_find_stats(&mut self) {
        let tab = &self.tabs[self.selected];
        let key = (tab.id, tab.edit_gen, self.find.opts.clone(), (tab.selection.0.min(tab.selection.1), tab.selection.0.max(tab.selection.1)));
        if self.find.stats_key.as_ref() == Some(&key) {
            return;
        }
        self.find.stats = match self.find.opts.build() {
            Ok(re) => {
                self.find.error = None;
                let total = search::count_matches(&tab.text, &re);
                let idx = search::match_index_at(&tab.text, &re, key.3 .0);
                Some((total, idx))
            }
            Err(e) => {
                self.find.error = if e == "empty" { None } else { Some(e) };
                None
            }
        };
        self.find.stats_key = Some(key);
    }

    pub fn goto_line(&mut self) {
        let input = self.goto.input.trim().to_string();
        let mut parts = input.split(|c| c == ':' || c == ',');
        let line: usize = match parts.next().and_then(|p| p.trim().parse().ok()) {
            Some(n) if n >= 1 => n,
            _ => {
                self.notify("Enter a line number (optionally line:column)");
                return;
            }
        };
        let col: usize = parts.next().and_then(|p| p.trim().parse().ok()).unwrap_or(1).max(1);
        let tab = self.tab_mut();
        let total = textops::line_count(&tab.text);
        let line = line.min(total);
        let start = textops::line_start_index(&tab.text, line);
        let line_len = tab.text.chars().skip(start).take_while(|c| *c != '\n').count();
        let pos = start + (col - 1).min(line_len);
        tab.selection = (pos, pos);
        tab.pending_selection = Some((pos, pos));
        tab.scroll_to_cursor = true;
        self.goto.open = false;
        self.focus_editor = true;
    }

    pub fn web_search(&mut self, ctx: &egui::Context) {
        let q = self.selected_text();
        if q.trim().is_empty() {
            return;
        }
        let template = self.settings.search_engine.url(&self.settings.custom_search_url);
        match util::search_url(&template, &q) {
            Some(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            None => self.notify("The search URL must start with http:// or https:// and contain {0}"),
        }
    }

    // ------------------------------------------------------------------ actions

    pub fn process_actions(&mut self, ctx: &egui::Context) {
        let actions = std::mem::take(&mut self.actions);
        for a in actions {
            self.run_action(ctx, a);
        }
    }

    fn run_action(&mut self, ctx: &egui::Context, a: Action) {
        match a {
            Action::NewTab => self.new_tab(),
            Action::NewWindow => {
                if let Ok(exe) = std::env::current_exe() {
                    // The new window doesn't touch the session file (that belongs to this one).
                    let _ = std::process::Command::new(exe).arg("--no-session").spawn();
                }
            }
            Action::Open => self.open_dialog(),
            Action::OpenRecent(p) => {
                self.open_path(Path::new(&p), false);
            }
            Action::Save => {
                let i = self.selected;
                self.save_tab(i, false);
            }
            Action::SaveAs => {
                let i = self.selected;
                self.save_tab(i, true);
            }
            Action::SaveAll => {
                self.save_all();
            }
            Action::Reload => {
                let t = self.tab();
                if t.path.is_none() {
                    self.notify("This document hasn't been saved yet");
                } else if t.is_modified() {
                    self.dialog = Some(Dialog::ConfirmReload { tab_id: t.id });
                } else {
                    self.reload_selected(None);
                }
            }
            Action::ReloadWithEncoding(enc) => {
                if self.tab().path.is_none() {
                    self.notify("This document hasn't been saved yet");
                } else {
                    self.reload_selected(Some(enc));
                }
            }
            Action::SaveWithEncoding(enc) => {
                self.tab_mut().encoding = enc;
                let i = self.selected;
                self.save_tab(i, false);
            }
            Action::SetLineEnding(le) => {
                self.tab_mut().line_ending = le;
                self.mark_session_dirty();
            }
            Action::CloseTab(i) => self.request_close_tab(i),
            Action::CloseOthers(i) => {
                let ids = self.tabs.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, t)| t.id).collect();
                self.close_many(ids);
            }
            Action::CloseToRight(i) => {
                let ids = self.tabs.iter().skip(i + 1).map(|t| t.id).collect();
                self.close_many(ids);
            }
            Action::CloseSaved => {
                let ids: Vec<u64> = self.tabs.iter().filter(|t| !t.is_modified()).map(|t| t.id).collect();
                for id in ids {
                    if let Some(i) = self.tab_index(id) {
                        self.close_tab_now(i);
                    }
                }
            }
            Action::SelectTab(i) => self.select(i),
            Action::NextTab => {
                let n = self.tabs.len();
                self.select((self.selected + 1) % n);
            }
            Action::PrevTab => {
                let n = self.tabs.len();
                self.select((self.selected + n - 1) % n);
            }
            Action::MoveTab { from, to } => {
                if from < self.tabs.len() && to < self.tabs.len() && from != to {
                    let t = self.tabs.remove(from);
                    self.tabs.insert(to, t);
                    if self.selected == from {
                        self.selected = to;
                    } else if from < self.selected && to >= self.selected {
                        self.selected -= 1;
                    } else if from > self.selected && to <= self.selected {
                        self.selected += 1;
                    }
                    self.mark_session_dirty();
                }
            }
            Action::Rename => {
                let t = self.tab();
                if t.path.is_some() {
                    self.dialog = Some(Dialog::Rename { tab_id: t.id, input: t.title(), error: None });
                } else {
                    self.notify("Save the document first, then you can rename it");
                }
            }
            Action::CopyPath(i) => {
                if let Some(p) = self.tabs.get(i).and_then(|t| t.path.clone()) {
                    ctx.copy_text(p.to_string_lossy().into_owned());
                    self.notify("Full path copied");
                }
            }
            Action::Reveal(i) => {
                if let Some(p) = self.tabs.get(i).and_then(|t| t.path.clone()) {
                    util::reveal_in_file_manager(&p);
                }
            }
            Action::Find { replace } => self.open_find(replace),
            Action::FindNext => {
                if self.find.opts.query.is_empty() {
                    self.open_find(false);
                } else {
                    self.find_step(true, false);
                }
            }
            Action::FindPrev => {
                if self.find.opts.query.is_empty() {
                    self.open_find(false);
                } else {
                    self.find_step(false, false);
                }
            }
            Action::Goto => {
                self.goto.open = true;
                self.goto.focus = true;
                self.goto.input.clear();
            }
            Action::WebSearch => self.web_search(ctx),
            Action::InsertDateTime => {
                let s = util::date_time_string();
                self.insert_text(&s);
            }
            Action::ToggleWrap => {
                let t = self.tab_mut();
                t.wrap = !t.wrap;
            }
            Action::TogglePreview => {
                let t = self.tab_mut();
                if t.is_markdown() {
                    t.show_preview = !t.show_preview;
                } else {
                    self.notify("Preview is available for Markdown files (.md)");
                }
            }
            Action::ToggleDiff => {
                let t = self.tab_mut();
                t.show_diff = !t.show_diff;
            }
            Action::ToggleSettings => self.show_settings = !self.show_settings,
            Action::ToggleFullScreen => {
                self.full_screen = !self.full_screen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.full_screen));
            }
            Action::ZoomIn => {
                let t = self.tab_mut();
                t.zoom = ((t.zoom + 0.1) * 10.0).round() / 10.0;
                t.zoom = t.zoom.clamp(0.25, 8.0);
            }
            Action::ZoomOut => {
                let t = self.tab_mut();
                t.zoom = ((t.zoom - 0.1) * 10.0).round() / 10.0;
                t.zoom = t.zoom.clamp(0.25, 8.0);
            }
            Action::ZoomReset => self.tab_mut().zoom = 1.0,
            Action::About => self.dialog = Some(Dialog::About),
            Action::Exit => self.request_exit(ctx),
            Action::SaveAndCloseTab(id) => {
                if let Some(i) = self.tab_index(id) {
                    if self.save_tab(i, false) {
                        if let Some(i) = self.tab_index(id) {
                            self.close_tab_now(i);
                        }
                    }
                }
                self.dialog = None;
            }
            Action::DiscardAndCloseTab(id) => {
                if let Some(i) = self.tab_index(id) {
                    self.close_tab_now(i);
                }
                self.dialog = None;
            }
            Action::SaveAllAndExit => {
                if self.save_all() {
                    self.finish_exit(ctx);
                }
                self.dialog = None;
            }
            Action::DiscardAndExit => {
                self.dialog = None;
                self.finish_exit(ctx);
            }
            Action::ConfirmReload(id) => {
                self.dialog = None;
                if let Some(i) = self.tab_index(id) {
                    self.selected = i;
                    self.reload_selected(None);
                }
            }
            Action::ConfirmRename(id, name) => self.do_rename(id, &name),
            Action::CloseDialog => self.dialog = None,
        }
    }

    fn do_rename(&mut self, id: u64, new_name: &str) {
        let Some(i) = self.tab_index(id) else {
            self.dialog = None;
            return;
        };
        let new_name = new_name.trim();
        let err = |this: &mut Self, msg: &str| {
            if let Some(Dialog::Rename { error, .. }) = &mut this.dialog {
                *error = Some(msg.to_string());
            }
        };
        if new_name.is_empty() || new_name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
            err(self, "That isn't a valid file name");
            return;
        }
        let Some(old) = self.tabs[i].path.clone() else { return };
        let new = old.with_file_name(new_name);
        if new == old {
            self.dialog = None;
            return;
        }
        if new.exists() {
            err(self, "A file with that name already exists");
            return;
        }
        match std::fs::rename(&old, &new) {
            Ok(()) => {
                self.tabs[i].path = Some(new);
                self.tabs[i].disk_mtime = std::fs::metadata(self.tabs[i].path.as_ref().unwrap()).and_then(|m| m.modified()).ok();
                self.dialog = None;
                self.mark_session_dirty();
            }
            Err(e) => err(self, &format!("Couldn't rename: {e}")),
        }
    }

    // ------------------------------------------------------------------ exit

    pub fn request_exit(&mut self, ctx: &egui::Context) {
        let any_modified = self.tabs.iter().any(|t| t.is_modified());
        if any_modified && !self.session_backup_active() {
            self.dialog = Some(Dialog::ConfirmExit);
        } else {
            self.finish_exit(ctx);
        }
    }

    fn finish_exit(&mut self, ctx: &egui::Context) {
        self.save_session_now();
        if self.settings_dirty {
            self.settings.save();
            self.settings_dirty = false;
        }
        self.allow_close = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    // ------------------------------------------------------------------ periodic work

    /// External-change detection for the selected file (cheap: one `stat` per second).
    pub fn check_disk_changes(&mut self) {
        if self.last_disk_check.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_disk_check = Instant::now();
        let default_le = self.settings.default_line_ending;
        let idx = self.selected;
        let Some(path) = self.tabs[idx].path.clone() else { return };
        match std::fs::metadata(&path) {
            Ok(meta) => {
                let mtime = meta.modified().ok();
                let tab = &mut self.tabs[idx];
                tab.missing_on_disk = false;
                if mtime.is_some() && mtime != tab.disk_mtime {
                    if tab.is_modified() {
                        tab.disk_mtime = mtime;
                        self.notify("This file was changed by another program. Press Ctrl+Shift+R to reload it.");
                    } else {
                        let enc = Some(tab.encoding);
                        let _ = default_le;
                        if tab.reload(enc, default_le).is_ok() {
                            self.notify("Reloaded: the file was changed by another program");
                        }
                    }
                }
            }
            Err(_) => {
                let tab = &mut self.tabs[idx];
                if !tab.missing_on_disk && tab.disk_mtime.is_some() {
                    tab.missing_on_disk = true;
                    self.notify("This file was moved or deleted. Save to write it again.");
                }
            }
        }
    }

    pub fn window_title(&self) -> String {
        let t = self.tab();
        format!("{}{} - Notepads", if t.is_modified() { "● " } else { "" }, t.title())
    }
}
