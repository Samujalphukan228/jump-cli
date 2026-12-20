// src/app.rs

use crate::store::VisitStats;
use crate::ui::layout::JumpLayout;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Default)]
pub struct SearchResults {
    pub query: String,
    pub matches: Vec<PathBuf>,
    pub local_count: usize,
    pub searching: bool,
    pub tick: u64,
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
        }
    }

    /// True when the main list is showing pins rather than directory matches.
    pub fn is_pin_view(&self) -> bool {
        self.is_pin_mode() || (self.results.matches.is_empty() && !self.matching_pins().is_empty())
    }

    pub fn visible_count(&self) -> usize {
        if self.is_pin_view() {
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

    pub fn move_up(&mut self) {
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
        let n = self.visible_count();
        if n == 0 {
            return;
        }
        self.selected = (self.selected + 1) % n;
    }

    pub fn page_up(&mut self, size: usize) {
        self.selected = self.selected.saturating_sub(size);
    }

    pub fn page_down(&mut self, size: usize) {
        let n = self.visible_count();
        if n == 0 {
            return;
        }
        self.selected = (self.selected + size).min(n - 1);
    }

    pub fn selected_path(&self) -> Option<&PathBuf> {
        let m = &self.results.matches;
        if m.is_empty() {
            None
        } else {
            Some(&m[self.selected.min(m.len() - 1)])
        }
    }

    /// Return the pin-name filter when the input is in `@name` pin mode.
    pub fn pin_query(&self) -> Option<&str> {
        self.input.trim_start().strip_prefix('@')
    }

    pub fn is_pin_mode(&self) -> bool {
        self.pin_query().is_some()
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
        self.selected = 0;
        self.scroll_offset = 0;
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            let ch = self.input[..self.cursor].chars().last().unwrap();
            self.cursor -= ch.len_utf8();
            self.input.remove(self.cursor);
            self.selected = 0;
            self.scroll_offset = 0;
        }
    }

    pub fn delete_char(&mut self) {
        if self.cursor < self.input.len() {
            self.input.remove(self.cursor);
            self.selected = 0;
            self.scroll_offset = 0;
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
        self.selected = 0;
        self.scroll_offset = 0;
    }

    /// Tab-complete the selected result's folder name as the current search token.
    pub fn complete_selected(&mut self) -> bool {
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
        self.selected = 0;
        self.scroll_offset = 0;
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
}
