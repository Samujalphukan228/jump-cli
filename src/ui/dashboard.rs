// src/ui/dashboard.rs

use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem},
    Frame,
};
use std::path::PathBuf;
use std::time::Duration;

use crate::config::*;
use crate::store::Store;
use crate::ui::chrome::{
    clear, draw_brand_bar, draw_card_frame, draw_empty_state, draw_hint_bar, draw_rule, inset,
    progress_meter, Hint,
};
use crate::ui::helpers::{tui_init, tui_restore};
use crate::utils::{format_time, shorten_path};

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

    let shell = inset(area, 1, 0);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(shell);

    draw_brand_bar(
        f,
        chunks[0],
        "JUMP",
        "memory",
        Some(&format!("{} places", store.frecency.len())),
    );
    draw_rule(f, chunks[1]);

    let has_pins = !store.pins.is_empty();
    if has_pins {
        let split = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
            .split(chunks[2]);
        draw_history_panel(
            f,
            store,
            split[0],
            state.history_selected,
            &mut state.history_scroll,
            !state.focus_pins,
        );
        draw_pins_panel(
            f,
            store,
            split[1],
            state.pins_selected,
            &mut state.pins_scroll,
            state.focus_pins,
        );
    } else {
        draw_history_panel(
            f,
            store,
            chunks[2],
            state.history_selected,
            &mut state.history_scroll,
            true,
        );
    }

    draw_rule(f, chunks[3]);
    let trail = if let Some(status) = &state.status {
        status.clone()
    } else if let Some(prev) = &store.prev {
        format!("prev: {}", shorten_path(&PathBuf::from(prev)))
    } else {
        "frecency + pins".to_string()
    };
    draw_hint_bar(
        f,
        chunks[4],
        &[
            Hint {
                key: "↑↓",
                label: "move",
            },
            Hint {
                key: "tab",
                label: "pane",
            },
            Hint {
                key: "⏎",
                label: "jump",
            },
            Hint {
                key: "d",
                label: "delete",
            },
            Hint {
                key: "u",
                label: "unpin",
            },
            Hint {
                key: "esc",
                label: "close",
            },
        ],
        Some(&trail),
    );
}

fn draw_history_panel(
    f: &mut Frame,
    store: &Store,
    area: Rect,
    selected: usize,
    scroll: &mut usize,
    focused: bool,
) {
    let entries = history_entries(store);
    let visible = area.height.saturating_sub(2) as usize;
    if !entries.is_empty() {
        clamp_scroll(scroll, selected, visible, entries.len());
    }
    let range = if entries.len() > visible && visible > 0 {
        format!(
            "{}-{}/{}",
            *scroll + 1,
            (*scroll + visible).min(entries.len()),
            entries.len()
        )
    } else {
        format!("{}", entries.len())
    };
    let title = format!(
        "FREQUENCY · {}{}",
        range,
        if focused { " · active" } else { "" }
    );
    let inner = draw_card_frame(f, area, &title);

    if entries.is_empty() {
        draw_empty_state(
            f,
            inner,
            "◎",
            "No history yet",
            "Jump somewhere — this panel learns where you go",
        );
        return;
    }

    let max = entries.first().map(|(_, s)| *s).unwrap_or(1.0);
    let sel = selected.min(entries.len() - 1);

    let items: Vec<ListItem> = entries
        .iter()
        .enumerate()
        .skip(*scroll)
        .take(visible)
        .map(|(i, (path, score))| {
            let is_sel = i == sel;
            let bg = if is_sel {
                if focused {
                    BG_SELECTED
                } else {
                    BG_SURFACE
                }
            } else {
                BG_CARD
            };
            let stats = store.frecency.get(*path);
            let visits = stats.map(|s| s.visits).unwrap_or(0);
            let last = stats.map(|s| s.last).unwrap_or(0);
            let missing = !PathBuf::from(path.as_str()).is_dir();
            let short = shorten_path(&PathBuf::from(path.as_str()));
            let pb = PathBuf::from(path.as_str());
            let name = pb
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string());
            let parent = short
                .rfind('/')
                .map(|p| format!("{}/", &short[..p]))
                .unwrap_or_default();
            let bar = progress_meter(*score, max, 10);
            let mut spans = vec![
                Span::styled(
                    if is_sel { "▎" } else { " " },
                    Style::default().fg(RAIL).bg(bg),
                ),
                Span::styled(format!("{:>02} ", i + 1), Style::default().fg(GHOST).bg(bg)),
                Span::styled(format!("{} ", bar), Style::default().fg(TEXT_DIM).bg(bg)),
                Span::styled(
                    format!("{:>5.0} ", score),
                    Style::default().fg(ACCENT_SOFT).bg(bg),
                ),
                Span::styled(
                    format!("{:>3}v ", visits),
                    Style::default().fg(MUTED).bg(bg),
                ),
                Span::styled(
                    format!("{:>4} ", format_time(last)),
                    Style::default().fg(MUTED).bg(bg),
                ),
                Span::styled(parent, Style::default().fg(MUTED).bg(bg)),
                Span::styled(
                    name,
                    if is_sel {
                        Style::default()
                            .fg(if focused { TEXT_BRIGHT } else { TEXT })
                            .bg(bg)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(TEXT).bg(bg)
                    },
                ),
            ];
            if missing {
                spans.push(Span::styled(
                    "  missing",
                    Style::default()
                        .fg(GHOST)
                        .bg(bg)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            ListItem::new(Line::from(spans)).style(Style::default().bg(bg))
        })
        .collect();

    f.render_widget(List::new(items), inner);
}

fn draw_pins_panel(
    f: &mut Frame,
    store: &Store,
    area: Rect,
    selected: usize,
    scroll: &mut usize,
    focused: bool,
) {
    let pins = pin_entries(store);
    let visible = area.height.saturating_sub(2) as usize;
    if !pins.is_empty() {
        clamp_scroll(scroll, selected, visible, pins.len());
    }
    let range = if pins.len() > visible && visible > 0 {
        format!(
            "{}-{}/{}",
            *scroll + 1,
            (*scroll + visible).min(pins.len()),
            pins.len()
        )
    } else {
        format!("{}", pins.len())
    };
    let title = format!("PINS · {}{}", range, if focused { " · active" } else { "" });
    let inner = draw_card_frame(f, area, &title);

    if pins.is_empty() {
        draw_empty_state(f, inner, "@", "No pins", "jump --pin name");
        return;
    }

    let sel = selected.min(pins.len() - 1);

    let items: Vec<ListItem> = pins
        .iter()
        .enumerate()
        .skip(*scroll)
        .take(visible)
        .map(|(i, (name, path))| {
            let is_sel = i == sel;
            let bg = if is_sel {
                if focused {
                    BG_SELECTED
                } else {
                    BG_SURFACE
                }
            } else {
                BG_CARD
            };
            let short = shorten_path(&PathBuf::from(path.as_str()));
            let exists = PathBuf::from(path.as_str()).is_dir();
            ListItem::new(Line::from(vec![
                Span::styled(
                    if is_sel { "▎" } else { " " },
                    Style::default().fg(RAIL).bg(bg),
                ),
                Span::styled(
                    format!(" @{:<8} ", name),
                    Style::default()
                        .fg(TEXT_BRIGHT)
                        .bg(bg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled("→ ", Style::default().fg(GHOST).bg(bg)),
                Span::styled(
                    if exists {
                        short
                    } else {
                        format!("{}  missing", short)
                    },
                    if is_sel {
                        Style::default().fg(TEXT_BRIGHT).bg(bg)
                    } else {
                        Style::default().fg(TEXT_DIM).bg(bg)
                    },
                ),
            ]))
            .style(Style::default().bg(bg))
        })
        .collect();

    f.render_widget(List::new(items), inner);
}
