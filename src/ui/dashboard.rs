// src/ui/dashboard.rs

use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::config::*;
use crate::store::Store;
use crate::ui::chrome::{
    clear, content_shell, draw_empty_state, draw_hint_bar, draw_pane_header, draw_top_bar,
    draw_vertical_rule, render_split_line, spans_width, truncate_text, Hint,
};
use crate::ui::helpers::{tui_init, tui_restore};
use crate::utils::{format_age, shorten_path};

#[derive(Default)]
struct DashboardState {
    focus_pins: bool,
    history_selected: usize,
    pins_selected: usize,
    history_scroll: usize,
    pins_scroll: usize,
    status: Option<String>,
}

fn history_entries(store: &Store) -> Vec<(&String, f64)> {
    let mut entries: Vec<(&String, f64)> = store
        .frecency
        .keys()
        .map(|k| (k, store.frecency_score(k)))
        .filter(|(_, s)| *s > 0.0)
        .collect();
    entries.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(b.0))
    });
    entries
}

fn pin_entries(store: &Store) -> Vec<(&String, &String)> {
    let mut pins: Vec<(&String, &String)> = store.pins.iter().collect();
    pins.sort_by_key(|(k, _)| k.as_str());
    pins
}

fn clamp_scroll(scroll: &mut usize, selected: usize, visible: usize, total: usize) {
    if visible == 0 || total == 0 {
        *scroll = 0;
        return;
    }
    if selected < *scroll {
        *scroll = selected;
    } else if selected >= *scroll + visible {
        *scroll = selected + 1 - visible;
    }
    let max_scroll = total.saturating_sub(visible);
    if *scroll > max_scroll {
        *scroll = max_scroll;
    }
}

fn range_label(total: usize, scroll: usize, visible: usize) -> String {
    if total > visible && visible > 0 {
        format!(
            "{}-{} of {}",
            scroll + 1,
            (scroll + visible).min(total),
            total
        )
    } else {
        String::new()
    }
}

fn split_path(path: &Path) -> (String, String) {
    let short = shorten_path(path);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| short.clone());
    let parent = path
        .parent()
        .map(shorten_path)
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| short.clone());
    (name, parent)
}

impl DashboardState {
    fn clamp(&mut self, store: &Store) {
        let hlen = history_entries(store).len();
        let plen = store.pins.len();
        self.history_selected = if hlen == 0 {
            0
        } else {
            self.history_selected.min(hlen - 1)
        };
        self.pins_selected = if plen == 0 {
            0
        } else {
            self.pins_selected.min(plen - 1)
        };
        if self.focus_pins && plen == 0 {
            self.focus_pins = false;
        }
    }

    fn move_by(&mut self, store: &Store, delta: isize) {
        let (selected, len) = if self.focus_pins {
            (self.pins_selected, store.pins.len())
        } else {
            (self.history_selected, history_entries(store).len())
        };
        if len == 0 {
            return;
        }
        let next = if delta < 0 {
            selected.saturating_sub(delta.unsigned_abs())
        } else {
            (selected + delta as usize).min(len - 1)
        };
        if self.focus_pins {
            self.pins_selected = next;
        } else {
            self.history_selected = next;
        }
    }

    fn selected_path(&self, store: &Store) -> Option<(PathBuf, bool)> {
        if self.focus_pins {
            pin_entries(store)
                .get(self.pins_selected)
                .map(|(_, path)| (PathBuf::from(path.as_str()), true))
        } else {
            history_entries(store)
                .get(self.history_selected)
                .map(|(path, _)| (PathBuf::from(path.as_str()), false))
        }
    }

    fn unpin_selected(&mut self, store: &mut Store) -> bool {
        if !self.focus_pins {
            self.status = Some("switch to pins (tab) to unpin".to_string());
            return false;
        }
        if let Some((name, _)) = pin_entries(store).get(self.pins_selected) {
            let name = (*name).clone();
            if store.pins.remove(&name).is_some() {
                self.status = Some(format!("unpinned @{}", name));
                self.clamp(store);
                return true;
            }
        }
        false
    }

    fn delete_selected(&mut self, store: &mut Store) -> bool {
        if self.focus_pins {
            if let Some((name, _)) = pin_entries(store).get(self.pins_selected) {
                let name = (*name).clone();
                if store.pins.remove(&name).is_some() {
                    self.status = Some(format!("removed pin @{}", name));
                    self.clamp(store);
                    return true;
                }
            }
        } else if let Some((path, _)) = history_entries(store).get(self.history_selected) {
            let path = (*path).clone();
            if store.frecency.remove(&path).is_some() {
                self.status = Some("removed history entry".to_string());
                self.clamp(store);
                return true;
            }
        }
        false
    }
}

pub fn run_list_dashboard(store: &mut Store) -> std::io::Result<Option<PathBuf>> {
    let mut terminal = tui_init()?;
    let mut state = DashboardState::default();
    state.clamp(store);
    let mut outcome: Option<PathBuf> = None;

    loop {
        terminal.draw(|f| draw_list(f, store, &mut state))?;
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
                    KeyCode::Char('j') | KeyCode::Down => state.move_by(store, 1),
                    KeyCode::Char('k') | KeyCode::Up => state.move_by(store, -1),
                    KeyCode::Char('n') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        state.move_by(store, 1)
                    }
                    KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        state.move_by(store, -1)
                    }
                    KeyCode::PageDown => state.move_by(store, 10),
                    KeyCode::PageUp => state.move_by(store, -10),
                    KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right => {
                        if !store.pins.is_empty() {
                            state.focus_pins = !state.focus_pins;
                            state.status = None;
                        }
                    }
                    KeyCode::Char('h') => {
                        if !store.pins.is_empty() {
                            state.focus_pins = false;
                            state.status = None;
                        }
                    }
                    KeyCode::Char('l') => {
                        if !store.pins.is_empty() {
                            state.focus_pins = true;
                            state.status = None;
                        }
                    }
                    KeyCode::Char('d') | KeyCode::Delete => {
                        if state.delete_selected(store) {
                            store.save();
                        }
                    }
                    KeyCode::Char('u') => {
                        if state.unpin_selected(store) {
                            store.save();
                        }
                    }
                    KeyCode::Enter => {
                        if let Some((path, is_pin)) = state.selected_path(store) {
                            if path.is_dir() {
                                outcome = Some(path);
                                break;
                            }
                            state.status = Some(format!(
                                "{} no longer exists{}",
                                path.display(),
                                if is_pin {
                                    " — pin kept, press d to remove"
                                } else {
                                    " — press d to remove"
                                }
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    tui_restore(&mut terminal);
    Ok(outcome)
}

fn draw_list(f: &mut Frame, store: &Store, state: &mut DashboardState) {
    state.clamp(store);
    let area = f.area();
    clear(f, area);

    let shell = content_shell(area);
    if shell.width < 24 || shell.height < 5 {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "jump",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            )))
            .style(Style::default().bg(BG)),
            shell,
        );
        return;
    }

    let compact = shell.height < 10;
    let chunks = if compact {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(2),
                Constraint::Length(1),
            ])
            .split(shell)
    } else {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(4),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .split(shell)
    };
    let (top_i, body_i, footer_i) = if compact { (0, 1, 2) } else { (0, 2, 4) };

    let history_count = history_entries(store).len();
    let pin_count = store.pins.len();
    let summary = format!("{} places  ·  {} pinned", history_count, pin_count);
    draw_top_bar(f, chunks[top_i], "library", &summary);

    let body = chunks[body_i];
    let has_pins = pin_count > 0;
    if has_pins && body.width >= 76 {
        let pin_w = ((body.width as u32 * 36 / 100) as u16).clamp(26, 38);
        let gap = 3u16;
        let hist_w = body.width.saturating_sub(pin_w + gap);
        let history_rect = Rect::new(body.x, body.y, hist_w, body.height);
        let gap_rect = Rect::new(body.x + hist_w, body.y, gap, body.height);
        let pins_rect = Rect::new(gap_rect.x + gap, body.y, pin_w, body.height);

        draw_history_panel(
            f,
            store,
            history_rect,
            state.history_selected,
            &mut state.history_scroll,
            !state.focus_pins,
        );
        draw_vertical_rule(f, Rect::new(gap_rect.x + 1, gap_rect.y, 1, gap_rect.height));
        draw_pins_panel(
            f,
            store,
            pins_rect,
            state.pins_selected,
            &mut state.pins_scroll,
            state.focus_pins,
        );
    } else if has_pins {
        if state.focus_pins {
            draw_pins_panel(
                f,
                store,
                body,
                state.pins_selected,
                &mut state.pins_scroll,
                true,
            );
        } else {
            draw_history_panel(
                f,
                store,
                body,
                state.history_selected,
                &mut state.history_scroll,
                true,
            );
        }
    } else {
        draw_history_panel(
            f,
            store,
            body,
            state.history_selected,
            &mut state.history_scroll,
            true,
        );
    }

    let mut hints = vec![Hint {
        key: "↑↓",
        label: "move",
    }];
    if has_pins {
        hints.push(Hint {
            key: "tab",
            label: "pane",
        });
    }
    hints.push(Hint {
        key: "⏎",
        label: "jump",
    });
    hints.push(Hint {
        key: "d",
        label: "remove",
    });
    if has_pins {
        hints.push(Hint {
            key: "u",
            label: "unpin",
        });
    }
    hints.push(Hint {
        key: "esc",
        label: "close",
    });

    let trail_owned: Option<(String, ratatui::style::Color)> = if let Some(status) = &state.status {
        let color = if status.contains("removed") || status.contains("unpinned") {
            SUCCESS
        } else if status.contains("switch") || status.contains("no longer") {
            WARNING
        } else {
            ACCENT_BRIGHT
        };
        Some((status.clone(), color))
    } else {
        store
            .prev
            .as_ref()
            .map(|prev| (format!("prev  {}", shorten_path(Path::new(prev))), MUTED))
    };
    let trail = trail_owned
        .as_ref()
        .map(|(text, color)| (text.as_str(), *color));
    draw_hint_bar(f, chunks[footer_i], &hints, trail);
}

fn draw_history_panel(
    f: &mut Frame,
    store: &Store,
    area: Rect,
    selected: usize,
    scroll: &mut usize,
    focused: bool,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let entries = history_entries(store);
    let visible = ((area.height.saturating_sub(2) as usize) / 2).max(1);
    if !entries.is_empty() {
        clamp_scroll(scroll, selected, visible, entries.len());
    } else {
        *scroll = 0;
    }

    let range = range_label(entries.len(), *scroll, visible);
    let mut right = Vec::new();
    if !range.is_empty() {
        right.push(Span::styled(range, Style::default().fg(MUTED)));
    }
    let badge = entries.len().to_string();
    draw_pane_header(
        f,
        Rect::new(area.x, area.y, area.width, 1),
        if focused { ACCENT } else { GHOST },
        "HISTORY",
        Some(&badge),
        focused,
        right,
    );

    if area.height < 3 {
        return;
    }
    let body = Rect::new(area.x, area.y + 2, area.width, area.height - 2);
    if entries.is_empty() {
        draw_empty_state(
            f,
            body,
            "◎",
            "No history yet",
            "Jump somewhere — this space learns your routes",
        );
        return;
    }

    let sel = selected.min(entries.len() - 1);
    for (row_idx, (idx, (path, _score))) in entries
        .iter()
        .enumerate()
        .skip(*scroll)
        .take(visible)
        .enumerate()
    {
        if (row_idx * 2) as u16 + 1 >= body.height {
            break;
        }
        let is_sel = idx == sel;
        let bg = if is_sel {
            if focused {
                BG_SELECTED
            } else {
                BG_HOVER
            }
        } else {
            BG
        };
        let rail_color = if focused { ACCENT } else { BORDER_BRIGHT };
        let rail = if is_sel {
            Span::styled("▌ ", Style::default().fg(rail_color).bg(bg))
        } else {
            Span::styled("  ", Style::default().bg(bg))
        };
        let pb = PathBuf::from(path.as_str());
        let (name, parent) = split_path(&pb);
        let stats = store.frecency.get(*path);
        let visits = stats.map(|s| s.visits).unwrap_or(0);
        let last = stats.map(|s| s.last).unwrap_or(0);
        let missing = !pb.is_dir();

        let name_style = if is_sel {
            Style::default()
                .fg(if focused { TEXT_BRIGHT } else { TEXT })
                .bg(bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT).bg(bg)
        };
        let mut first = vec![rail.clone(), Span::styled(name, name_style)];
        if missing {
            first.push(Span::styled(
                "  missing",
                Style::default()
                    .fg(DANGER)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ));
        }
        let right1 = vec![Span::styled(
            format_age(last),
            Style::default()
                .fg(if is_sel { TEXT_DIM } else { MUTED })
                .bg(bg),
        )];
        let first_rect = Rect::new(area.x, body.y + (row_idx * 2) as u16, area.width, 1);
        render_split_line(f, first_rect, first, right1, bg);

        let right2 = if visits > 0 {
            vec![Span::styled(
                format!("{} visits", visits),
                Style::default()
                    .fg(if is_sel { TEXT_DIM } else { MUTED })
                    .bg(bg),
            )]
        } else {
            vec![]
        };
        let parent_budget = (area.width as usize)
            .saturating_sub(spans_width(&right2) + 1)
            .saturating_sub(2);
        let second = vec![
            rail,
            Span::styled(
                truncate_text(&parent, parent_budget),
                Style::default()
                    .fg(if is_sel { TEXT_DIM } else { MUTED })
                    .bg(bg),
            ),
        ];
        let second_rect = Rect::new(area.x, body.y + (row_idx * 2 + 1) as u16, area.width, 1);
        render_split_line(f, second_rect, second, right2, bg);
    }
}

fn draw_pins_panel(
    f: &mut Frame,
    store: &Store,
    area: Rect,
    selected: usize,
    scroll: &mut usize,
    focused: bool,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let pins = pin_entries(store);
    let visible = ((area.height.saturating_sub(2) as usize) / 2).max(1);
    if !pins.is_empty() {
        clamp_scroll(scroll, selected, visible, pins.len());
    } else {
        *scroll = 0;
    }

    let range = range_label(pins.len(), *scroll, visible);
    let mut right = Vec::new();
    if !range.is_empty() {
        right.push(Span::styled(range, Style::default().fg(MUTED)));
    }
    let badge = pins.len().to_string();
    draw_pane_header(
        f,
        Rect::new(area.x, area.y, area.width, 1),
        if focused { PIN } else { GHOST },
        "PINS",
        Some(&badge),
        focused,
        right,
    );

    if area.height < 3 {
        return;
    }
    let body = Rect::new(area.x, area.y + 2, area.width, area.height - 2);
    if pins.is_empty() {
        draw_empty_state(
            f,
            body,
            "◆",
            "No pins",
            "jump --pin NAME, or press ctrl+t in the jump TUI",
        );
        return;
    }

    let sel = selected.min(pins.len() - 1);
    for (row_idx, (idx, (name, path))) in pins
        .iter()
        .enumerate()
        .skip(*scroll)
        .take(visible)
        .enumerate()
    {
        if (row_idx * 2) as u16 + 1 >= body.height {
            break;
        }
        let is_sel = idx == sel;
        let bg = if is_sel {
            if focused {
                BG_SELECTED
            } else {
                BG_HOVER
            }
        } else {
            BG
        };
        let rail_color = if focused { PIN } else { BORDER_BRIGHT };
        let rail = if is_sel {
            Span::styled("▌ ", Style::default().fg(rail_color).bg(bg))
        } else {
            Span::styled("  ", Style::default().bg(bg))
        };
        let pb = PathBuf::from(path.as_str());
        let (_, parent) = split_path(&pb);
        let short = shorten_path(&pb);
        let exists = pb.is_dir();
        let visits = store
            .frecency
            .get(path.as_str())
            .map(|s| s.visits)
            .unwrap_or(0);

        let first = vec![
            rail.clone(),
            Span::styled(
                format!("@{}", name),
                Style::default().fg(PIN).bg(bg).add_modifier(Modifier::BOLD),
            ),
        ];
        let right1 = if exists {
            vec![]
        } else {
            vec![Span::styled(
                "missing",
                Style::default()
                    .fg(DANGER)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            )]
        };
        let first_rect = Rect::new(area.x, body.y + (row_idx * 2) as u16, area.width, 1);
        render_split_line(f, first_rect, first, right1, bg);

        let right2 = if visits > 0 {
            vec![Span::styled(
                format!("{} visits", visits),
                Style::default()
                    .fg(if is_sel { TEXT_DIM } else { MUTED })
                    .bg(bg),
            )]
        } else {
            vec![]
        };
        let path_budget = (area.width as usize)
            .saturating_sub(spans_width(&right2) + 1)
            .saturating_sub(2);
        let display_path = if short.is_empty() { parent } else { short };
        let second = vec![
            rail,
            Span::styled(
                truncate_text(&display_path, path_budget),
                Style::default()
                    .fg(if is_sel { TEXT_DIM } else { MUTED })
                    .bg(bg),
            ),
        ];
        let second_rect = Rect::new(area.x, body.y + (row_idx * 2 + 1) as u16, area.width, 1);
        render_split_line(f, second_rect, second, right2, bg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::VisitStats;
    use ratatui::{backend::TestBackend, Terminal};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn dashboard_draws_empty_and_populated_states() {
        let mut state = DashboardState::default();
        let mut term = Terminal::new(TestBackend::new(100, 26)).unwrap();
        let empty = Store::default();
        term.draw(|f| draw_list(f, &empty, &mut state)).unwrap();

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut store = Store::default();
        store.frecency.insert(
            "/tmp/project".into(),
            VisitStats {
                visits: 4,
                last: now,
            },
        );
        store.pins.insert("work".into(), "/tmp/project".into());
        store.prev = Some("/tmp".into());
        term.draw(|f| draw_list(f, &store, &mut state)).unwrap();

        state.focus_pins = true;
        term.draw(|f| draw_list(f, &store, &mut state)).unwrap();

        let mut narrow = Terminal::new(TestBackend::new(70, 20)).unwrap();
        narrow.draw(|f| draw_list(f, &store, &mut state)).unwrap();
    }
}
