// src/app.rs

use crate::store::VisitStats;
use crate::ui::layout::JumpLayout;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Default)]
pub struct SearchResults {
    pub query: String,
    pub matches: Vec<PathBuf>,
    pub local_count: usize,
    pub searching: bool,
    pub tick: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PaneFocus {
    #[default]
    Main,
    Side,
}

/// Which list is displayed in the secondary pane beside the main list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidePane {
    Recents,
    Pins,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerEntry {
    pub path: PathBuf,
    pub is_dir: bool,
}

/// Immediate children of one directory, unfiltered and sorted dirs-first.
#[derive(Clone, Default)]
pub struct Explorer {
    pub dir: PathBuf,
    pub entries: Vec<ExplorerEntry>,
}

impl Explorer {
    pub fn load(dir: &Path) -> std::io::Result<Self> {
        let mut named: Vec<(String, ExplorerEntry)> = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            let path = entry.path();
            let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false)
                || std::fs::metadata(&path)
                    .map(|m| m.is_dir())
                    .unwrap_or(false);
            let name = entry.file_name().to_string_lossy().into_owned();
            named.push((name, ExplorerEntry { path, is_dir }));
        }
        named.sort_by(|a, b| {
            b.1.is_dir
                .cmp(&a.1.is_dir)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
                .then_with(|| a.0.cmp(&b.0))
        });
        Ok(Self {
            dir: dir.to_path_buf(),
            entries: named.into_iter().map(|(_, e)| e).collect(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateKind {
    File,
    Directory,
}

impl CreateKind {
    pub fn label(self) -> &'static str {
        match self {
            CreateKind::File => "NEW FILE",
            CreateKind::Directory => "NEW FOLDER",
        }
    }

    pub fn noun(self) -> &'static str {
        match self {
            CreateKind::File => "file",
            CreateKind::Directory => "folder",
        }
    }
}

/// Inline new-file / new-folder prompt shown in the search bar.
#[derive(Clone, Debug)]
pub struct CreatePrompt {
    pub kind: CreateKind,
    saved_filter: String,
    saved_cursor: usize,
    saved_selected: usize,
    saved_scroll: usize,
    pub error: Option<String>,
}

/// Confirmation shown before deleting the selected explorer entry.
#[derive(Clone, Debug)]
pub struct DeleteConfirm {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub non_empty: bool,
    pub error: Option<String>,
}

/// View state saved when drilling into a folder with `→`.
enum SavedView {
    Search {
        input: String,
        cursor: usize,
        selected: usize,
        scroll_offset: usize,
        focus: PaneFocus,
        side_selected: usize,
        side_scroll: usize,
        results: SearchResults,
    },
    Explorer {
        input: String,
        cursor: usize,
        selected: usize,
        scroll_offset: usize,
        explorer: Explorer,
    },
}

pub struct App {
    pub input: String,
    pub cursor: usize,
    pub selected: usize,
    pub scroll_offset: usize,
    pub results: SearchResults,
    pub pins: HashMap<String, String>,
    pub frecency: HashMap<String, VisitStats>,
    pub layout: JumpLayout,
    pub status: Option<String>,
    pub local_enabled: bool,
    pub explorer: Option<Explorer>,
    pub create: Option<CreatePrompt>,
    pub delete_confirm: Option<DeleteConfirm>,
    pub focus: PaneFocus,
    pub side_selected: usize,
    pub side_scroll: usize,
    nav_stack: Vec<SavedView>,
}

impl App {
    pub fn new(
        initial_query: &str,
        pins: HashMap<String, String>,
        frecency: HashMap<String, VisitStats>,
        local_enabled: bool,
    ) -> Self {
        Self {
            input: initial_query.to_string(),
            cursor: initial_query.len(),
            selected: 0,
            scroll_offset: 0,
            results: SearchResults::default(),
            pins,
            frecency,
            layout: JumpLayout::default(),
            status: None,
            local_enabled,
            explorer: None,
            create: None,
            delete_confirm: None,
            focus: PaneFocus::Main,
            side_selected: 0,
            side_scroll: 0,
            nav_stack: Vec::new(),
        }
    }

    pub fn is_explorer(&self) -> bool {
        self.explorer.is_some()
    }

    pub fn is_create_prompt(&self) -> bool {
        self.create.is_some()
    }

    pub fn is_delete_confirm(&self) -> bool {
        self.delete_confirm.is_some()
    }

    /// Frecency-ranked recently visited paths.
    pub fn recent_entries(&self) -> Vec<(&String, f64, u64, u64)> {
        let mut entries: Vec<(&String, f64, u64, u64)> = self
            .frecency
            .iter()
            .filter(|(_, s)| s.visits > 0)
            .map(|(k, s)| (k, self.frecency_score(k), s.visits, s.last))
            .filter(|(_, score, _, _)| *score > 0.0)
            .collect();
        entries.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(b.0))
        });
        entries
    }

    /// The secondary pane shown beside the main list, if any.
    pub fn side_pane(&self) -> Option<SidePane> {
        if self.is_explorer() {
            return None;
        }
        if self.is_pin_view() {
            if self.input.is_empty() {
                return Some(SidePane::Recents);
            }
            return None;
        }
        if !self.input.is_empty()
            && !self.results.matches.is_empty()
            && !self.matching_pins().is_empty()
        {
            Some(SidePane::Pins)
        } else {
            None
        }
    }

    pub fn has_side_pane(&self) -> bool {
        self.side_pane().is_some()
    }

    pub fn is_side_focused(&self) -> bool {
        self.focus == PaneFocus::Side && self.has_side_pane()
    }

    pub fn side_len(&self) -> usize {
        match self.side_pane() {
            Some(SidePane::Recents) => self.recent_entries().len(),
            Some(SidePane::Pins) => self.matching_pins().len(),
            None => 0,
        }
    }

    pub fn clamp_side_selected(&mut self) {
        let n = self.side_len();
        if n == 0 {
            self.side_selected = 0;
            self.side_scroll = 0;
        } else if self.side_selected >= n {
            self.side_selected = n - 1;
        }
    }

    pub fn set_focus(&mut self, focus: PaneFocus) {
        self.focus = if focus == PaneFocus::Side && !self.has_side_pane() {
            PaneFocus::Main
        } else {
            focus
        };
        if self.focus == PaneFocus::Side {
            self.clamp_side_selected();
        }
    }

    /// Move focus to the left-hand pane (`Ctrl+←`).
    pub fn focus_left(&mut self) -> bool {
        let Some(kind) = self.side_pane() else {
            return false;
        };
        let target = match kind {
            SidePane::Recents => PaneFocus::Main,
            SidePane::Pins => PaneFocus::Side,
        };
        self.set_focus(target);
        true
    }

    /// Move focus to the right-hand pane (`Ctrl+→`).
    pub fn focus_right(&mut self) -> bool {
        let Some(kind) = self.side_pane() else {
            return false;
        };
        let target = match kind {
            SidePane::Recents => PaneFocus::Side,
            SidePane::Pins => PaneFocus::Main,
        };
        self.set_focus(target);
        true
    }

    /// Currently selected path in the secondary pane.
    pub fn side_selected_path(&self) -> Option<PathBuf> {
        let idx = self.side_selected;
        match self.side_pane()? {
            SidePane::Recents => {
                let entries = self.recent_entries();
                entries
                    .get(idx.min(entries.len().saturating_sub(1)))
                    .filter(|_| !entries.is_empty())
                    .map(|(path, _, _, _)| PathBuf::from(path.as_str()))
            }
            SidePane::Pins => {
                let pins = self.matching_pins();
                pins.get(idx.min(pins.len().saturating_sub(1)))
                    .filter(|_| !pins.is_empty())
                    .map(|(_, path)| PathBuf::from(path.as_str()))
            }
        }
    }

    /// Existing directory targeted by `Enter` in the secondary pane.
    pub fn side_target(&self) -> Option<PathBuf> {
        self.side_selected_path().filter(|path| path.exists())
    }

    /// `Enter` target of whichever pane currently has focus.
    pub fn focused_target(&self) -> Option<PathBuf> {
        if self.is_side_focused() {
            self.side_target()
        } else {
            self.selection_target()
        }
    }

    pub fn adjust_side_scroll(&mut self, h: usize) {
        if h == 0 {
            return;
        }
        if self.side_selected < self.side_scroll {
            self.side_scroll = self.side_selected;
        } else if self.side_selected >= self.side_scroll + h {
            self.side_scroll = self.side_selected - h + 1;
        }
        let max = self.side_len().saturating_sub(h);
        if self.side_scroll > max {
            self.side_scroll = max;
        }
    }

    /// Text used to filter the current explorer listing. While the create
    /// prompt is open, the typed name is isolated from the saved filter so
    /// the list behind the prompt stays stable.
    pub fn filter_text(&self) -> &str {
        match &self.create {
            Some(prompt) => &prompt.saved_filter,
            None => &self.input,
        }
    }

    /// Open the inline create prompt for the current explorer folder (`Ctrl+f`
    /// for a file, `Ctrl+d` for a folder).
    pub fn open_create_prompt(&mut self, kind: CreateKind) -> bool {
        if self.create.is_some() || self.delete_confirm.is_some() || !self.is_explorer() {
            return false;
        }
        self.create = Some(CreatePrompt {
            kind,
            saved_filter: std::mem::take(&mut self.input),
            saved_cursor: self.cursor,
            saved_selected: self.selected,
            saved_scroll: self.scroll_offset,
            error: None,
        });
        self.input.clear();
        self.cursor = 0;
        true
    }

    /// Close the prompt without creating anything, restoring the filter and
    /// selection that were active when it opened.
    pub fn cancel_create_prompt(&mut self) -> bool {
        match self.create.take() {
            Some(prompt) => {
                self.input = prompt.saved_filter;
                self.cursor = prompt.saved_cursor;
                self.selected = prompt.saved_selected;
                self.scroll_offset = prompt.saved_scroll;
                true
            }
            None => false,
        }
    }

    fn set_prompt_error(&mut self, message: String) {
        if let Some(prompt) = self.create.as_mut() {
            prompt.error = Some(message);
        }
    }

    /// Create the file/folder named by the prompt input inside the explorer's
    /// current folder. Existing paths are never overwritten.
    pub fn submit_create_prompt(&mut self) -> bool {
        let Some(prompt) = self.create.as_ref() else {
            return false;
        };
        let kind = prompt.kind;
        let dir = match &self.explorer {
            Some(exp) => exp.dir.clone(),
            None => return false,
        };
        let name = self.input.trim().to_string();
        if name.is_empty() {
            self.set_prompt_error("name cannot be empty".to_string());
            return false;
        }
        if name == "." || name == ".." {
            self.set_prompt_error("invalid name".to_string());
            return false;
        }
        if name.contains('/') || name.contains('\0') {
            self.set_prompt_error("name cannot contain /".to_string());
            return false;
        }
        let target = dir.join(&name);
        let result = match kind {
            CreateKind::File => std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map(|_| ()),
            CreateKind::Directory => std::fs::create_dir(&target),
        };
        if let Err(err) = result {
            let message = if err.kind() == std::io::ErrorKind::AlreadyExists {
                format!("already exists: {}", name)
            } else {
                format!("could not create {}: {}", kind.noun(), err)
            };
            self.set_prompt_error(message);
            return false;
        }

        let listing = match Explorer::load(&dir) {
            Ok(listing) => listing,
            Err(_) => {
                // The entry exists even if the refreshing read failed; leave
                // the prompt open so the user sees an error instead of a
                // silently stale list.
                self.create = None;
                self.input.clear();
                self.cursor = 0;
                self.status = Some(format!("created {} {}", kind.noun(), name));
                return true;
            }
        };
        let new_index = listing
            .entries
            .iter()
            .position(|entry| entry.path == target)
            .unwrap_or(0);
        self.create = None;
        self.explorer = Some(listing);
        self.input.clear();
        self.cursor = 0;
        self.selected = new_index;
        self.scroll_offset = 0;
        self.status = Some(format!("created {} {}", kind.noun(), name));
        true
    }

    /// Open the delete confirmation for the selected explorer entry (`Ctrl+x`).
    pub fn open_delete_confirm(&mut self) -> bool {
        if self.delete_confirm.is_some() || self.create.is_some() || !self.is_explorer() {
            return false;
        }
        let Some(entry) = self.selected_explorer_entry() else {
            return false;
        };
        let name = entry
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| entry.path.to_string_lossy().into_owned());
        let non_empty = if entry.is_dir {
            std::fs::read_dir(&entry.path)
                .map(|mut it| it.next().is_some())
                .unwrap_or(false)
        } else {
            false
        };
        self.delete_confirm = Some(DeleteConfirm {
            name,
            path: entry.path,
            is_dir: entry.is_dir,
            non_empty,
            error: None,
        });
        true
    }

    pub fn cancel_delete_confirm(&mut self) -> bool {
        self.delete_confirm.take().is_some()
    }

    /// Delete the confirmed entry. Directories are removed recursively;
    /// symlinks are unlinked without following them.
    pub fn confirm_delete(&mut self) -> bool {
        let Some(confirm) = self.delete_confirm.as_ref() else {
            return false;
        };
        let path = confirm.path.clone();
        let is_dir = confirm.is_dir;
        let name = confirm.name.clone();
        let result: std::io::Result<()> = match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
                std::fs::remove_file(&path)
            }
            Ok(_) => std::fs::remove_dir_all(&path),
            Err(err) => Err(err),
        };
        if let Err(err) = result {
            let noun = if is_dir { "folder" } else { "file" };
            let message = if err.kind() == std::io::ErrorKind::NotFound {
                format!("already gone: {}", name)
            } else {
                format!("could not delete {} {}: {}", noun, name, err)
            };
            if let Some(confirm) = self.delete_confirm.as_mut() {
                confirm.error = Some(message);
            }
            return false;
        }

        let noun = if is_dir { "folder" } else { "file" };
        if let Some(exp) = &self.explorer {
            let dir = exp.dir.clone();
            if let Ok(listing) = Explorer::load(&dir) {
                self.explorer = Some(listing);
            }
        }
        self.delete_confirm = None;
        let visible = self.visible_count();
        if visible == 0 {
            self.selected = 0;
            self.scroll_offset = 0;
        } else if self.selected >= visible {
            self.selected = visible - 1;
            self.scroll_offset = self.scroll_offset.min(self.selected);
        }
        self.status = Some(format!("deleted {} {}", noun, name));
        true
    }

    /// Entries of the current explorer folder that match the typed filter.
    pub fn visible_entries(&self) -> Vec<&ExplorerEntry> {
        let Some(exp) = &self.explorer else {
            return Vec::new();
        };
        let q = self.filter_text().trim().to_lowercase();
        if q.is_empty() {
            return exp.entries.iter().collect();
        }
        let mut scored: Vec<(i64, &ExplorerEntry)> = exp
            .entries
            .iter()
            .filter_map(|e| {
                let name = e
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let score = crate::search::match_quality(&name, &q);
                if score == i64::MIN {
                    None
                } else {
                    Some((score, e))
                }
            })
            .collect();
        scored.sort_by(|(sa, a), (sb, b)| {
            sb.cmp(sa)
                .then_with(|| b.is_dir.cmp(&a.is_dir))
                .then_with(|| a.path.cmp(&b.path))
        });
        scored.into_iter().map(|(_, e)| e).collect()
    }

    pub fn selected_explorer_entry(&self) -> Option<ExplorerEntry> {
        let entries = self.visible_entries();
        if entries.is_empty() {
            None
        } else {
            entries
                .get(self.selected.min(entries.len() - 1))
                .map(|e| (*e).clone())
        }
    }

    /// Enter/Final action target. In the explorer, selecting a file resolves to
    /// the folder that contains it so the shell can `cd` there.
    pub fn selection_target(&self) -> Option<PathBuf> {
        if let Some(exp) = &self.explorer {
            let entry = self.selected_explorer_entry()?;
            if entry.is_dir {
                return Some(entry.path);
            }
            return entry
                .path
                .parent()
                .map(Path::to_path_buf)
                .or_else(|| Some(exp.dir.clone()));
        }
        if self.is_pin_view() {
            let pins = self.matching_pins();
            return pins
                .get(self.selected)
                .map(|(_, path)| PathBuf::from(path.as_str()))
                .filter(|p| p.exists());
        }
        self.selected_path()
    }

    /// Drill into the selected folder (`→`). Returns false when the selection
    /// is not an existing directory or when it is a file.
    pub fn enter_selected(&mut self) -> bool {
        let target = if self.explorer.is_some() {
            match self.selected_explorer_entry() {
                Some(entry) if entry.is_dir => entry.path,
                _ => return false,
            }
        } else if self.is_side_focused() {
            match self.side_selected_path() {
                Some(path) if path.is_dir() => path,
                _ => return false,
            }
        } else if self.is_pin_view() {
            let pins = self.matching_pins();
            match pins.get(self.selected) {
                Some((_, path)) if Path::new(path.as_str()).is_dir() => {
                    PathBuf::from(path.as_str())
                }
                _ => return false,
            }
        } else {
            match self.selected_path() {
                Some(path) if path.is_dir() => path,
                _ => return false,
            }
        };
        let listing = match Explorer::load(&target) {
            Ok(listing) => listing,
            Err(err) => {
                self.status = Some(format!("cannot open {}: {}", target.display(), err));
                return false;
            }
        };
        let frame = if let Some(exp) = &self.explorer {
            SavedView::Explorer {
                input: self.input.clone(),
                cursor: self.cursor,
                selected: self.selected,
                scroll_offset: self.scroll_offset,
                explorer: exp.clone(),
            }
        } else {
            SavedView::Search {
                input: self.input.clone(),
                cursor: self.cursor,
                selected: self.selected,
                scroll_offset: self.scroll_offset,
                focus: self.focus,
                side_selected: self.side_selected,
                side_scroll: self.side_scroll,
                results: self.results.clone(),
            }
        };
        self.nav_stack.push(frame);
        self.input.clear();
        self.cursor = 0;
        self.selected = 0;
        self.scroll_offset = 0;
        self.focus = PaneFocus::Main;
        self.status = None;
        self.explorer = Some(listing);
        true
    }

    /// Go back one level (`←`), restoring the previous folder listing and
    /// filter, or the previous search results when leaving the explorer.
    pub fn navigate_up(&mut self) -> bool {
        match self.nav_stack.pop() {
            Some(SavedView::Search {
                input,
                cursor,
                selected,
                scroll_offset,
                focus,
                side_selected,
                side_scroll,
                results,
            }) => {
                self.input = input;
                self.cursor = cursor;
                self.selected = selected;
                self.scroll_offset = scroll_offset;
                self.focus = focus;
                self.side_selected = side_selected;
                self.side_scroll = side_scroll;
                self.results = results;
                self.explorer = None;
                self.clamp_side_selected();
                true
            }
            Some(SavedView::Explorer {
                input,
                cursor,
                selected,
                scroll_offset,
                explorer,
            }) => {
                self.input = input;
                self.cursor = cursor;
                self.selected = selected;
                self.scroll_offset = scroll_offset;
                self.explorer = Some(explorer);
                true
            }
            None => false,
        }
    }

    /// True when the main list is showing pins rather than directory matches.
    pub fn is_pin_view(&self) -> bool {
        if self.is_explorer() {
            return false;
        }
        self.is_pin_mode() || (self.results.matches.is_empty() && !self.matching_pins().is_empty())
    }

    pub fn visible_count(&self) -> usize {
        if self.is_explorer() {
            self.visible_entries().len()
        } else if self.is_pin_view() {
            self.matching_pins().len()
        } else {
            self.results.matches.len()
        }
    }

    pub fn clamp_selected(&mut self) {
        let n = self.visible_count();
        if n == 0 {
            self.selected = 0;
            self.scroll_offset = 0;
        } else if self.selected >= n {
            self.selected = n - 1;
        }
    }

    fn side_move_up(&mut self) {
        let n = self.side_len();
        if n == 0 {
            return;
        }
        if self.side_selected == 0 {
            self.side_selected = n - 1;
        } else {
            self.side_selected -= 1;
        }
    }

    fn side_move_down(&mut self) {
        let n = self.side_len();
        if n == 0 {
            return;
        }
        self.side_selected = (self.side_selected + 1) % n;
    }

    pub fn move_up(&mut self) {
        if self.is_side_focused() {
            self.side_move_up();
            return;
        }
        let n = self.visible_count();
        if n == 0 {
            return;
        }
        if self.selected == 0 {
            self.selected = n - 1;
        } else {
            self.selected -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.is_side_focused() {
            self.side_move_down();
            return;
        }
        let n = self.visible_count();
        if n == 0 {
            return;
        }
        self.selected = (self.selected + 1) % n;
    }

    pub fn page_up(&mut self, size: usize) {
        if self.is_side_focused() {
            self.side_selected = self.side_selected.saturating_sub(size);
            return;
        }
        self.selected = self.selected.saturating_sub(size);
    }

    pub fn page_down(&mut self, size: usize) {
        if self.is_side_focused() {
            let n = self.side_len();
            if n == 0 {
                return;
            }
            self.side_selected = (self.side_selected + size).min(n - 1);
            return;
        }
        let n = self.visible_count();
        if n == 0 {
            return;
        }
        self.selected = (self.selected + size).min(n - 1);
    }

    pub fn selected_path(&self) -> Option<PathBuf> {
        if self.is_explorer() {
            return self.selected_explorer_entry().map(|e| e.path);
        }
        let m = &self.results.matches;
        if m.is_empty() {
            None
        } else {
            Some(m[self.selected.min(m.len() - 1)].clone())
        }
    }

    /// Return the pin-name filter when the input is in `@name` pin mode.
    pub fn pin_query(&self) -> Option<&str> {
        self.input.trim_start().strip_prefix('@')
    }

    pub fn is_pin_mode(&self) -> bool {
        !self.is_explorer() && self.pin_query().is_some()
    }

    pub fn matching_pins(&self) -> Vec<(&String, &String)> {
        if let Some(raw) = self.pin_query() {
            let q = raw.trim().to_lowercase();
            let mut v: Vec<_> = self
                .pins
                .iter()
                .filter(|(k, _)| k.to_lowercase().contains(&q))
                .collect();
            v.sort_by(|(ak, _), (bk, _)| {
                let a = ak.to_lowercase();
                let b = bk.to_lowercase();
                let a_exact = a == q;
                let b_exact = b == q;
                let a_prefix = a.starts_with(&q);
                let b_prefix = b.starts_with(&q);
                b_exact
                    .cmp(&a_exact)
                    .then_with(|| b_prefix.cmp(&a_prefix))
                    .then_with(|| ak.cmp(bk))
            });
            return v;
        }
        if self.input.is_empty() {
            let mut v: Vec<_> = self.pins.iter().collect();
            v.sort_by_key(|(k, _)| k.as_str());
            return v;
        }
        let q = self.input.to_lowercase();
        let mut v: Vec<_> = self
            .pins
            .iter()
            .filter(|(k, v)| k.to_lowercase().contains(&q) || v.to_lowercase().contains(&q))
            .collect();
        v.sort_by_key(|(k, _)| k.as_str());
        v
    }

    pub fn frecency_score(&self, path: &str) -> f64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        crate::store::frecency_score_for(&self.frecency, path, now)
    }

    pub fn adjust_scroll(&mut self, h: usize) {
        if h == 0 {
            return;
        }
        if self.selected < self.scroll_offset {
            self.scroll_offset = self.selected;
        } else if self.selected >= self.scroll_offset + h {
            self.scroll_offset = self.selected - h + 1;
        }
    }

    pub fn clear_input(&mut self) {
        self.input.clear();
        self.cursor = 0;
        self.selected = 0;
        self.scroll_offset = 0;
        self.focus = PaneFocus::Main;
        self.side_selected = 0;
        self.side_scroll = 0;
    }

    fn reset_selection_after_edit(&mut self) {
        if let Some(prompt) = self.create.as_mut() {
            prompt.error = None;
        } else {
            self.selected = 0;
            self.scroll_offset = 0;
            self.focus = PaneFocus::Main;
            self.side_selected = 0;
            self.side_scroll = 0;
        }
    }

    pub fn delete_word(&mut self) {
        while self.cursor > 0 {
            let last = self.input[..self.cursor].chars().last().unwrap_or(' ');
            self.cursor -= last.len_utf8();
            self.input.remove(self.cursor);
            if matches!(last, ' ' | '/' | '-' | '_') {
                break;
            }
        }
        self.reset_selection_after_edit();
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            let ch = self.input[..self.cursor].chars().last().unwrap();
            self.cursor -= ch.len_utf8();
            self.input.remove(self.cursor);
            self.reset_selection_after_edit();
        }
    }

    pub fn delete_char(&mut self) {
        if self.cursor < self.input.len() {
            self.input.remove(self.cursor);
            self.reset_selection_after_edit();
        }
    }

    pub fn cursor_left(&mut self) {
        if self.cursor > 0 {
            let ch = self.input[..self.cursor].chars().last().unwrap();
            self.cursor -= ch.len_utf8();
        }
    }

    pub fn cursor_right(&mut self) {
        if self.cursor < self.input.len() {
            let ch = self.input[self.cursor..].chars().next().unwrap();
            self.cursor += ch.len_utf8();
        }
    }

    fn is_word_char(c: char) -> bool {
        c.is_alphanumeric() || c == '_' || c == '-' || c == '.'
    }

    fn prev_word_boundary(&self) -> usize {
        let mut i = self.cursor;
        while i > 0 {
            let ch = self.input[..i].chars().last().unwrap();
            if Self::is_word_char(ch) {
                break;
            }
            i -= ch.len_utf8();
        }
        while i > 0 {
            let ch = self.input[..i].chars().last().unwrap();
            if !Self::is_word_char(ch) {
                break;
            }
            i -= ch.len_utf8();
        }
        i
    }

    fn next_word_boundary(&self) -> usize {
        let mut i = self.cursor;
        while i < self.input.len() {
            let ch = self.input[i..].chars().next().unwrap();
            if Self::is_word_char(ch) {
                break;
            }
            i += ch.len_utf8();
        }
        while i < self.input.len() {
            let ch = self.input[i..].chars().next().unwrap();
            if !Self::is_word_char(ch) {
                break;
            }
            i += ch.len_utf8();
        }
        i
    }

    pub fn cursor_word_left(&mut self) {
        self.cursor = self.prev_word_boundary();
    }

    pub fn cursor_word_right(&mut self) {
        self.cursor = self.next_word_boundary();
    }

    pub fn delete_word_forward(&mut self) {
        if self.cursor >= self.input.len() {
            return;
        }
        let end = self.next_word_boundary();
        self.input.replace_range(self.cursor..end, "");
        self.reset_selection_after_edit();
    }

    /// Tab-complete the selected result's folder name as the current search token.
    pub fn complete_selected(&mut self) -> bool {
        if self.is_side_focused() {
            if let Some(SidePane::Pins) = self.side_pane() {
                let pins = self.matching_pins();
                let name = match pins.get(self.side_selected.min(pins.len().saturating_sub(1))) {
                    Some((name, _)) if !pins.is_empty() => (*name).clone(),
                    _ => return false,
                };
                self.input = format!("@{}", name);
                self.cursor = self.input.len();
                self.selected = 0;
                self.scroll_offset = 0;
                self.focus = PaneFocus::Main;
                self.side_selected = 0;
                self.side_scroll = 0;
                return true;
            }
            return false;
        }
        if self.is_pin_mode() {
            let pins = self.matching_pins();
            let name = match pins.get(self.selected.min(pins.len().saturating_sub(1))) {
                Some((name, _)) if !pins.is_empty() => (*name).clone(),
                _ => return false,
            };
            self.input = format!("@{}", name);
            self.cursor = self.input.len();
            self.selected = 0;
            self.scroll_offset = 0;
            return true;
        }
        let name = match self.selected_path() {
            Some(path) => match path.file_name().and_then(|n| n.to_str()) {
                Some(n) if !n.is_empty() => n.to_string(),
                _ => return false,
            },
            None => return false,
        };
        let token_start = self
            .input
            .rfind(char::is_whitespace)
            .map(|i| i + 1)
            .unwrap_or(0);
        let last_token = self.input[token_start..].to_string();
        if last_token.is_empty() {
            if !self.input.is_empty() && !self.input.ends_with(char::is_whitespace) {
                self.input.push(' ');
            }
            self.input.push_str(&name);
        } else if name.to_lowercase().starts_with(&last_token.to_lowercase()) {
            self.input.replace_range(token_start.., &name);
        } else if last_token.to_lowercase() != name.to_lowercase() {
            self.input.push(' ');
            self.input.push_str(&name);
        }
        self.cursor = self.input.len();
        self.selected = 0;
        self.scroll_offset = 0;
        true
    }

    pub fn insert_char(&mut self, c: char) {
        self.input.insert(self.cursor, c);
        self.cursor += c.len_utf8();
        self.reset_selection_after_edit();
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn app_with(input: &str, pins: &[(&str, &str)]) -> App {
        let map: HashMap<String, String> = pins
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        App::new(input, map, HashMap::new(), true)
    }

    fn pin_names(app: &App) -> Vec<String> {
        app.matching_pins()
            .into_iter()
            .map(|(k, _)| k.clone())
            .collect()
    }

    #[test]
    fn pin_mode_matches_only_pin_names_with_exact_first() {
        let app = app_with(
            "@a",
            &[("a", "/tmp/one"), ("ab", "/tmp/two"), ("b", "/tmp/a-path")],
        );
        assert_eq!(app.pin_query(), Some("a"));
        assert!(app.is_pin_mode());
        assert_eq!(pin_names(&app), vec!["a", "ab"]);

        let none = app_with("@projects", &[("work", "/projects/xyz")]);
        assert!(none.matching_pins().is_empty());
    }

    #[test]
    fn non_pin_input_matches_names_and_paths() {
        let app = app_with("proj", &[("work", "/projects/xyz"), ("play", "/tmp/play")]);
        assert_eq!(pin_names(&app), vec!["work"]);
        let empty = app_with("", &[("z", "/z"), ("a", "/a")]);
        assert_eq!(pin_names(&empty), vec!["a", "z"]);
    }

    #[test]
    fn pin_list_navigation_uses_pin_matches() {
        let mut app = app_with("@", &[("a", "/tmp/a"), ("ab", "/tmp/ab"), ("b", "/tmp/b")]);
        assert!(app.is_pin_view());
        assert_eq!(app.visible_count(), 3);
        app.move_down();
        assert_eq!(app.selected, 1);
        app.move_down();
        assert_eq!(app.selected, 2);
        app.move_down();
        assert_eq!(app.selected, 0);
        app.page_down(10);
        assert_eq!(app.selected, 2);

        let filtered = app_with("proj", &[("work", "/projects/xyz")]);
        assert!(filtered.is_pin_view());
        assert_eq!(filtered.visible_count(), 1);
    }

    #[test]
    fn navigation_and_clamping() {
        let mut app = app_with("", &[]);
        app.results.matches = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        app.move_down();
        assert_eq!(app.selected, 1);
        app.move_down();
        assert_eq!(app.selected, 0);
        app.move_up();
        assert_eq!(app.selected, 1);
        app.page_down(10);
        assert_eq!(app.selected, 1);
        app.page_up(1);
        assert_eq!(app.selected, 0);
        app.adjust_scroll(1);
        app.move_down();
        app.adjust_scroll(1);
        assert_eq!(app.scroll_offset, 1);
        app.results.matches.clear();
        app.clamp_selected();
        assert_eq!(app.selected, 0);
        assert_eq!(app.scroll_offset, 0);
    }

    #[test]
    fn editing_operations_respect_cursor() {
        let mut app = app_with("foo bar baz", &[]);
        app.cursor = 4;
        app.delete_word_forward();
        assert_eq!(app.input, "foo  baz");
        app.insert_char('x');
        assert_eq!(app.input, "foo x baz");
        app.cursor = app.input.len();
        app.backspace();
        assert_eq!(app.input, "foo x ba");
        app.cursor = 1;
        app.delete_char();
        assert_eq!(app.input, "fo x ba");
        app.cursor = app.input.len();
        app.cursor_word_left();
        assert_eq!(app.cursor, 5);
        app.cursor_word_right();
        assert_eq!(app.cursor, app.input.len());
        app.clear_input();
        assert!(app.input.is_empty());
        assert_eq!(app.cursor, 0);
    }

    #[test]
    fn delete_word_removes_previous_word() {
        let mut app = app_with("alpha beta gamma", &[]);
        app.delete_word();
        assert_eq!(app.input, "alpha beta");
        app.clear_input();
        app.insert_char('é');
        app.insert_char('x');
        app.backspace();
        assert_eq!(app.input, "é");
    }

    #[test]
    fn complete_selected_completes_result_or_pin_token() {
        let mut app = app_with("al", &[]);
        app.results.matches = vec![PathBuf::from("/tmp/alpha")];
        assert!(app.complete_selected());
        assert_eq!(app.input, "alpha");

        let mut app = app_with("pro", &[]);
        app.results.matches = vec![PathBuf::from("/tmp/alpha")];
        assert!(app.complete_selected());
        assert_eq!(app.input, "pro alpha");

        let mut app = app_with("@wo", &[("work", "/tmp/work"), ("world", "/tmp/world")]);
        assert!(app.complete_selected());
        assert_eq!(app.input, "@work");
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "jump-app-test-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry_names(app: &App) -> Vec<String> {
        app.visible_entries()
            .iter()
            .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn explorer_drills_in_lists_children_filters_and_navigates_back() {
        let root = temp_dir("explorer");
        let project = root.join("nexxupp");
        std::fs::create_dir_all(project.join("web-app")).unwrap();
        std::fs::write(project.join("readme.md"), "hi").unwrap();
        std::fs::write(project.join(".env"), "secret").unwrap();

        // Start in search view with nexxupp selected.
        let mut app = app_with("", &[]);
        app.results.matches = vec![project.clone()];
        assert_eq!(app.visible_count(), 1);

        // → enters the folder and shows dirs first, then files.
        assert!(app.enter_selected());
        assert!(app.is_explorer());
        assert_eq!(app.explorer.as_ref().unwrap().dir, project);
        assert_eq!(entry_names(&app), vec!["web-app", ".env", "readme.md"]);
        assert!(app.input.is_empty());

        // Filtering matches children synchronously.
        for ch in "web".chars() {
            app.insert_char(ch);
        }
        assert_eq!(entry_names(&app), vec!["web-app"]);
        assert_eq!(app.selection_target(), Some(project.join("web-app")));

        // → enters the subfolder; filter is saved and restored on ←.
        assert!(app.enter_selected());
        assert_eq!(app.explorer.as_ref().unwrap().dir, project.join("web-app"));
        assert!(app.visible_entries().is_empty());
        assert!(!app.enter_selected());
        assert!(app.navigate_up());
        assert_eq!(app.explorer.as_ref().unwrap().dir, project);
        assert_eq!(app.input, "web");
        assert_eq!(entry_names(&app), vec!["web-app"]);

        // Selecting a file targets its containing folder on Enter.
        app.input.clear();
        app.selected = 2;
        assert_eq!(app.selected_path(), Some(project.join("readme.md")));
        assert_eq!(app.selection_target(), Some(project.clone()));
        // → on a file does nothing.
        assert!(!app.enter_selected());
        assert_eq!(app.explorer.as_ref().unwrap().dir, project);

        // ← leaves the explorer and restores the previous search results.
        assert!(app.navigate_up());
        assert!(!app.is_explorer());
        assert!(app.results.matches.contains(&project));
        assert!(!app.navigate_up());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn explorer_filter_ranking_prefers_dirs_and_exact_names() {
        let root = temp_dir("filter");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src-old.txt"), "x").unwrap();
        std::fs::write(root.join("my-src-file"), "x").unwrap();

        let mut app = app_with("", &[]);
        app.results.matches = vec![root.clone()];
        assert!(app.enter_selected());
        for ch in "src".chars() {
            app.insert_char(ch);
        }
        let names = entry_names(&app);
        assert_eq!(names[0], "src");
        assert!(names.contains(&"src-old.txt".to_string()));
        assert!(names.contains(&"my-src-file".to_string()));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn create_prompt_creates_files_and_folders_without_overwriting() {
        let root = temp_dir("create");
        let project = root.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let mut app = app_with("", &[]);
        app.results.matches = vec![project.clone()];
        assert!(app.enter_selected());

        // Not available outside explorer mode.
        let mut search_app = app_with("x", &[]);
        assert!(!search_app.open_create_prompt(CreateKind::File));

        // New file: any extension, empty, selected after creation.
        assert!(app.open_create_prompt(CreateKind::File));
        assert!(app.is_create_prompt());
        for ch in "notes.md".chars() {
            app.insert_char(ch);
        }
        assert!(app.submit_create_prompt());
        assert!(!app.is_create_prompt());
        let file = project.join("notes.md");
        assert!(file.is_file());
        assert_eq!(std::fs::metadata(&file).unwrap().len(), 0);
        assert_eq!(app.selected_path(), Some(file.clone()));

        // Duplicate file name is rejected and never overwritten.
        std::fs::write(&file, "keep").unwrap();
        assert!(app.open_create_prompt(CreateKind::File));
        for ch in "notes.md".chars() {
            app.insert_char(ch);
        }
        assert!(!app.submit_create_prompt());
        assert!(app.is_create_prompt());
        assert!(app
            .create
            .as_ref()
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("already exists"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep");
        // Editing clears the error.
        app.insert_char('x');
        assert!(app.create.as_ref().unwrap().error.is_none());
        assert!(app.cancel_create_prompt());

        // Invalid names are rejected.
        for bad in ["", "  ", ".", "..", "a/b"] {
            assert!(app.open_create_prompt(CreateKind::File));
            for ch in bad.chars() {
                app.insert_char(ch);
            }
            assert!(!app.submit_create_prompt(), "should reject {:?}", bad);
            assert!(app.is_create_prompt());
            assert!(app.cancel_create_prompt());
        }

        // New folder is created, selected, and becomes the Enter target.
        assert!(app.open_create_prompt(CreateKind::Directory));
        for ch in "new-comp".chars() {
            app.insert_char(ch);
        }
        assert!(app.submit_create_prompt());
        let new_dir = project.join("new-comp");
        assert!(new_dir.is_dir());
        assert_eq!(app.selection_target(), Some(new_dir.clone()));

        // Cancel restores filter, cursor and selection; typing does not move
        // the selection behind the prompt.
        app.input = "no".into();
        app.cursor = 2;
        app.selected = 0;
        app.scroll_offset = 0;
        assert!(app.open_create_prompt(CreateKind::File));
        for ch in "zzz".chars() {
            app.insert_char(ch);
        }
        assert_eq!(app.filter_text(), "no");
        assert_eq!(app.selected, 0);
        assert!(app.cancel_create_prompt());
        assert_eq!(app.input, "no");
        assert_eq!(app.cursor, 2);
        assert_eq!(app.selected, 0);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn delete_confirm_cancels_and_removes_files_and_folders() {
        let root = temp_dir("delete");
        let project = root.join("project");
        std::fs::create_dir_all(project.join("nested/deep")).unwrap();
        std::fs::write(project.join("nested/deep/child.txt"), "x").unwrap();
        std::fs::write(project.join("notes.md"), "keep").unwrap();

        let mut app = app_with("", &[]);
        assert!(!app.open_delete_confirm());
        app.results.matches = vec![project.clone()];
        assert!(app.enter_selected());
        assert_eq!(entry_names(&app), vec!["nested", "notes.md"]);

        // Cancelling leaves the entry untouched.
        app.selected = 1;
        assert!(app.open_delete_confirm());
        assert!(app.is_delete_confirm());
        assert!(!app.open_create_prompt(CreateKind::File));
        let confirm = app.delete_confirm.as_ref().unwrap();
        assert_eq!(confirm.name, "notes.md");
        assert!(!confirm.is_dir);
        assert!(app.cancel_delete_confirm());
        assert!(!app.is_delete_confirm());
        assert!(project.join("notes.md").exists());

        // Confirming removes the file.
        assert!(app.open_delete_confirm());
        assert!(app.confirm_delete());
        assert!(!app.is_delete_confirm());
        assert!(!project.join("notes.md").exists());
        assert!(app.status.as_deref().unwrap().contains("deleted file"));
        assert_eq!(entry_names(&app), vec!["nested"]);

        // Confirming removes a non-empty folder recursively and clamps selection.
        app.selected = 0;
        assert!(app.open_delete_confirm());
        assert!(app.delete_confirm.as_ref().unwrap().is_dir);
        assert!(app.delete_confirm.as_ref().unwrap().non_empty);
        assert!(app.confirm_delete());
        assert!(!project.join("nested").exists());
        assert!(app.status.as_deref().unwrap().contains("deleted folder"));
        assert!(entry_names(&app).is_empty());
        assert_eq!(app.selected, 0);

        // A missing entry reports an error and keeps the confirmation open.
        std::fs::write(project.join("gone.txt"), "x").unwrap();
        app.explorer = Some(Explorer::load(&project).unwrap());
        app.selected = 0;
        assert!(app.open_delete_confirm());
        std::fs::remove_file(project.join("gone.txt")).unwrap();
        assert!(!app.confirm_delete());
        assert!(app.is_delete_confirm());
        assert!(app
            .delete_confirm
            .as_ref()
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("already gone"));
        assert!(app.cancel_delete_confirm());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn recents_sidebar_focuses_scrolls_and_restores_after_explorer() {
        let root = temp_dir("recents");
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut pins = HashMap::new();
        pins.insert(
            "alpha".to_string(),
            root.join("r0").to_string_lossy().into_owned(),
        );
        pins.insert(
            "beta".to_string(),
            root.join("r1").to_string_lossy().into_owned(),
        );
        let mut frecency = HashMap::new();
        for i in 0..6u64 {
            let dir = root.join(format!("r{}", i));
            std::fs::create_dir_all(&dir).unwrap();
            frecency.insert(
                dir.to_string_lossy().into_owned(),
                VisitStats {
                    visits: 20 - i,
                    last: now,
                },
            );
        }
        let mut app = App::new("", pins, frecency, true);

        // Start screen: pins are the main pane, recents are the side pane.
        assert_eq!(app.side_pane(), Some(SidePane::Recents));
        assert!(app.focus_right());
        assert!(app.is_side_focused());
        assert_eq!(app.focus, PaneFocus::Side);
        let first = app.side_selected_path().unwrap();
        app.move_down();
        assert_eq!(app.side_selected, 1);
        assert_eq!(app.selected, 0, "moving in the sidebar must not move pins");
        let side_pick = app.side_selected_path().unwrap();
        assert_ne!(side_pick, first);
        assert_eq!(app.focused_target(), Some(side_pick.clone()));

        // Ctrl+← focuses the pins pane; main navigation works independently.
        assert!(app.focus_left());
        assert!(!app.is_side_focused());
        app.move_down();
        assert_eq!(app.selected, 1);
        assert_eq!(app.side_selected, 1);

        // Side pane scroll offset follows its own selection.
        assert!(app.focus_right());
        app.side_selected = 5;
        app.adjust_side_scroll(2);
        assert_eq!(app.side_scroll, 4);
        app.side_selected = 0;
        app.adjust_side_scroll(2);
        assert_eq!(app.side_scroll, 0);

        // Per-pane scrolling with the mouse wheel still works.
        app.side_selected = 4;
        app.adjust_side_scroll(2);
        assert_eq!(app.side_scroll, 3);
        app.side_selected = 1;
        app.adjust_side_scroll(2);
        assert_eq!(app.side_scroll, 1);

        // Typing snaps focus back to the main search/pins pane.
        app.insert_char('a');
        assert_eq!(app.focus, PaneFocus::Main);
        assert_eq!(app.side_selected, 0);
        assert_eq!(app.side_scroll, 0);
        app.input.clear();
        app.cursor = 0;
        app.focus = PaneFocus::Main;

        // Drilling into a recent folder from the side pane restores its focus.
        assert!(app.focus_right());
        app.side_selected = 2;
        let target = app.side_selected_path().unwrap();
        assert!(app.enter_selected());
        assert_eq!(app.explorer.as_ref().unwrap().dir, target);
        assert!(app.navigate_up());
        assert!(app.is_side_focused());
        assert_eq!(app.side_selected, 2);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn search_pins_sidebar_navigates_and_completes() {
        let root = temp_dir("side-pins");
        let alpha = root.join("alpha");
        let beta = root.join("beta");
        std::fs::create_dir_all(&alpha).unwrap();
        std::fs::create_dir_all(&beta).unwrap();
        let mut pins = HashMap::new();
        pins.insert("alpha".to_string(), alpha.to_string_lossy().into_owned());
        pins.insert("beta".to_string(), beta.to_string_lossy().into_owned());
        let mut app = App::new("a", pins, HashMap::new(), true);
        app.results.matches = vec![alpha.clone(), beta.clone()];

        assert_eq!(app.side_pane(), Some(SidePane::Pins));
        assert_eq!(app.side_len(), 2);
        // In the search layout the pins sidebar is on the left.
        assert!(app.focus_left());
        assert!(app.is_side_focused());
        assert!(app.focus_right());
        assert!(!app.is_side_focused());
        assert!(app.focus_left());

        app.move_down();
        assert_eq!(app.side_selected, 1);
        assert_eq!(app.selected, 0);
        assert_eq!(app.focused_target(), Some(beta.clone()));

        // Tab completes the pinned name from the focused sidebar.
        assert!(app.complete_selected());
        assert_eq!(app.input, "@beta");
        assert_eq!(app.focus, PaneFocus::Main);
        assert_eq!(app.side_selected, 0);

        let _ = std::fs::remove_dir_all(root);
    }
}
