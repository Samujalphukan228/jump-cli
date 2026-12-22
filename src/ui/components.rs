// src/ui/components.rs

use ratatui::{
    layout::{Alignment, Margin, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};
use std::path::{Path, PathBuf};

use crate::app::{App, SidePane};
use crate::config::*;
use crate::search::parse_query;
use crate::ui::chrome::{
    cursor_blink, draw_box, draw_empty_state, draw_hint_bar, draw_jump_success, draw_pane_header,
    draw_scroll_track, render_split_line, spans_width, spinner, truncate_text, Hint,
};
use crate::utils::{shorten_path, time_ago_label};

fn dir_parts(path: &Path) -> (String, String) {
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
        .unwrap_or_default();
    (name, parent)
}

/// Mark which characters of `name` are matched by `query` (substring first, then fuzzy).
fn highlight_mask(name: &str, query: &str) -> Vec<bool> {
    let chars: Vec<char> = name.chars().collect();
    let mut mask = vec![false; chars.len()];
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    if q.is_empty() || chars.is_empty() {
        return mask;
    }
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    if q.len() <= lower.len() {
        if let Some(pos) = lower.windows(q.len()).position(|w| w == q.as_slice()) {
            for slot in mask.iter_mut().skip(pos).take(q.len()) {
                *slot = true;
            }
            return mask;
        }
    }
    let mut qi = 0usize;
    for (i, ch) in lower.iter().enumerate() {
        if qi < q.len() && *ch == q[qi] {
            mask[i] = true;
            qi += 1;
        }
    }
    if qi == q.len() {
        mask
    } else {
        vec![false; chars.len()]
    }
}

fn highlight_spans(name: &str, query: &str, base: Style, matched: Style) -> Vec<Span<'static>> {
    let chars: Vec<char> = name.chars().collect();
    let mask = highlight_mask(name, query);
    if chars.is_empty() {
        return vec![];
    }
    if !mask.iter().any(|m| *m) {
        return vec![Span::styled(name.to_string(), base)];
    }
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let on = mask[i];
        let start = i;
        while i < chars.len() && mask[i] == on {
            i += 1;
        }
        let chunk: String = chars[start..i].iter().collect();
        spans.push(Span::styled(chunk, if on { matched } else { base }));
    }
    spans
}

pub fn draw_search_bar(f: &mut Frame, app: &App, area: Rect) {
    if let Some(confirm) = &app.delete_confirm {
        let question = if confirm.is_dir {
            if confirm.non_empty {
                format!(
                    "Delete folder {} and everything inside it? (y/N)",
                    confirm.name
                )
            } else {
                format!("Delete folder {}? (y/N)", confirm.name)
            }
        } else {
            format!("Delete file {}? (y/N)", confirm.name)
        };
        if area.width < 8 || area.height < 3 {
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_text(&question, area.width as usize),
                    Style::default().fg(DANGER).add_modifier(Modifier::BOLD),
                )))
                .style(Style::default().bg(BG_INSET)),
                area,
            );
            return;
        }
        draw_box(f, area, BG_INSET, DANGER);
        let inner = area.inner(Margin::new(2, 1));
        if inner.height == 0 || inner.width < 4 {
            return;
        }
        let chip = " DELETE ";
        let chip_w = chip.chars().count() as u16;
        let show_chip = chip_w + 12 <= inner.width;
        let left_w = if show_chip {
            inner.width.saturating_sub(chip_w + 1)
        } else {
            inner.width
        };
        let spans = vec![
            Span::styled(
                "! ",
                Style::default().fg(DANGER).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                truncate_text(&question, left_w.saturating_sub(2) as usize),
                Style::default().fg(TEXT_BRIGHT),
            ),
        ];
        f.render_widget(
            Paragraph::new(Line::from(spans)).style(Style::default().bg(BG_INSET)),
            Rect::new(inner.x, inner.y, left_w, 1),
        );
        if show_chip {
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    chip,
                    Style::default()
                        .fg(DANGER)
                        .bg(BG_CARD)
                        .add_modifier(Modifier::BOLD),
                )))
                .style(Style::default().bg(BG_CARD))
                .alignment(Alignment::Right),
                Rect::new(inner.x + inner.width - chip_w, inner.y, chip_w, 1),
            );
        }
        return;
    }
    if area.width < 8 || area.height < 3 {
        let line = vec![
            Span::styled(
                "❯ ",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(app.input.clone(), Style::default().fg(TEXT_BRIGHT)),
        ];
        f.render_widget(
            Paragraph::new(Line::from(line)).style(Style::default().bg(BG_INSET)),
            area,
        );
        return;
    }

    let prompt_error = app
        .create
        .as_ref()
        .is_some_and(|prompt| prompt.error.is_some());
    let active = if app.is_create_prompt() {
        true
    } else if app.is_explorer() {
        !app.input.is_empty()
    } else {
        !app.input.is_empty() || app.results.searching || app.is_pin_mode()
    };
    let border = if prompt_error {
        DANGER
    } else if app.is_create_prompt() {
        ACCENT
    } else if app.is_pin_mode() {
        ACCENT_DIM
    } else if active {
        BORDER_BRIGHT
    } else {
        BORDER
    };
    draw_box(f, area, BG_INSET, border);

    let inner = area.inner(Margin::new(2, 1));
    if inner.height == 0 || inner.width < 4 {
        return;
    }

    let searching = !app.is_explorer() && app.results.searching;
    let (dot, label, dot_fg, label_fg) = if let Some(prompt) = &app.create {
        ("+", prompt.kind.label(), ACCENT, TEXT_DIM)
    } else if app.is_explorer() {
        ("▸", "BROWSE", ACCENT, TEXT_DIM)
    } else if app.is_pin_mode() {
        ("@", "PIN MODE", PIN, PIN)
    } else if searching {
        (spinner(app.results.tick), "SEARCHING", ACCENT, TEXT_DIM)
    } else if app.local_enabled {
        ("●", "LOCAL + GLOBAL", ACCENT, TEXT_DIM)
    } else {
        ("○", "GLOBAL ONLY", MUTED, MUTED)
    };
    let dot_span = format!(" {} ", dot);
    let label_span = format!("{} ", label);
    let chip_w = dot_span.chars().count() + label_span.chars().count();
    let show_chip = chip_w + 10 <= inner.width as usize;

    let left_w = if show_chip {
        inner.width.saturating_sub(chip_w as u16 + 1)
    } else {
        inner.width
    };

    let prompt_color = if app.is_pin_mode() { PIN } else { ACCENT };
    let mut spans = vec![
        Span::styled(
            "❯",
            Style::default()
                .fg(prompt_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];

    let available = left_w.saturating_sub(2) as usize;
    if app.input.is_empty() {
        if available > 0 {
            spans.push(Span::styled(
                if cursor_blink() { "▏" } else { " " },
                Style::default()
                    .fg(ACCENT_BRIGHT)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                truncate_text(
                    if let Some(prompt) = &app.create {
                        match prompt.kind {
                            crate::app::CreateKind::File => "filename, e.g. notes.txt",
                            crate::app::CreateKind::Directory => "folder name",
                        }
                    } else if app.is_explorer() {
                        "Filter this folder"
                    } else {
                        "Search directories, @pins, or ./paths"
                    },
                    available.saturating_sub(1),
                ),
                Style::default().fg(MUTED),
            ));
        }
    } else if available > 0 {
        let chars: Vec<char> = app.input.chars().collect();
        let cursor_idx = app.input[..app.cursor.min(app.input.len())]
            .chars()
            .count()
            .min(chars.len());
        let start = cursor_idx.saturating_sub(available.saturating_sub(1));
        let end = (start + available).min(chars.len());
        let before: String = chars[start..cursor_idx.min(end)].iter().collect();
        if !before.is_empty() {
            spans.push(Span::styled(before, Style::default().fg(TEXT_BRIGHT)));
        }
        let cursor_style = Style::default()
            .fg(ACCENT_BRIGHT)
            .add_modifier(Modifier::BOLD);
        if cursor_idx < chars.len() {
            let current = chars[cursor_idx].to_string();
            let current_style = if cursor_blink() {
                cursor_style
            } else {
                Style::default().fg(TEXT_BRIGHT)
            };
            spans.push(Span::styled(current, current_style));
            let after: String = chars[cursor_idx + 1..end].iter().collect();
            if !after.is_empty() {
                spans.push(Span::styled(after, Style::default().fg(TEXT_BRIGHT)));
            }
        } else {
            spans.push(Span::styled(
                if cursor_blink() { "▏" } else { " " },
                cursor_style,
            ));
        }
    }

    f.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(BG_INSET)),
        Rect::new(inner.x, inner.y, left_w, 1),
    );

    if show_chip {
        let chip_x = inner.x + inner.width - chip_w as u16;
        let chip = Line::from(vec![
            Span::styled(
                dot_span,
                Style::default()
                    .fg(dot_fg)
                    .bg(BG_CARD)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(label_span, Style::default().fg(label_fg).bg(BG_CARD)),
        ]);
        f.render_widget(
            Paragraph::new(chip).style(Style::default().bg(BG_CARD)),
            Rect::new(chip_x, inner.y, chip_w as u16, 1),
        );
    }
}

pub fn draw_matches_panel(f: &mut Frame, app: &mut App, area: Rect) -> Rect {
    let searching = app.results.searching;
    let query = app.input.clone();
    let local_count = app.results.local_count;
    let tick = app.results.tick;
    let matches: Vec<PathBuf> = app.results.matches.clone();

    let badge = if matches.is_empty() {
        None
    } else {
        Some(matches.len().to_string())
    };
    let mut right: Vec<Span<'static>> = Vec::new();
    if searching {
        right.push(Span::styled(
            format!("{} live", spinner(tick)),
            Style::default().fg(ACCENT),
        ));
    }
    if !matches.is_empty() {
        if searching {
            right.push(Span::styled("   ", Style::default()));
        }
        let total = matches.len();
        right.push(Span::styled(
            format!("● {} local", local_count),
            Style::default().fg(ACCENT),
        ));
        right.push(Span::styled("   ", Style::default()));
        right.push(Span::styled(
            format!("○ {} global", total.saturating_sub(local_count)),
            Style::default().fg(MUTED),
        ));
    } else if !query.is_empty() && !searching {
        right.push(Span::styled("no matches", Style::default().fg(MUTED)));
    }

    if area.height == 0 {
        return area;
    }
    let header = Rect::new(area.x, area.y, area.width, 1);
    draw_pane_header(
        f,
        header,
        ACCENT,
        "RESULTS",
        badge.as_deref(),
        !app.is_side_focused(),
        right,
    );

    let rows = Rect::new(
        area.x,
        area.y + 2.min(area.height),
        area.width,
        area.height.saturating_sub(2),
    );
    if rows.height == 0 || rows.width == 0 {
        return rows;
    }

    if matches.is_empty() {
        if searching {
            draw_empty_state(
                f,
                rows,
                spinner(tick),
                "Searching…",
                "Scanning nearby and configured folders",
            );
        } else {
            draw_empty_state(
                f,
                rows,
                "∅",
                "Nothing matched",
                "Try fewer words or a different spelling",
            );
        }
        return rows;
    }

    let list_height = rows.height as usize;
    app.adjust_scroll(list_height);
    let scroll_offset = app.scroll_offset;
    let selected = app.selected;
    let name_query = parse_query(&query).name_query;

    let track_w = if matches.len() > list_height { 1 } else { 0 };
    let row_width = rows.width.saturating_sub(track_w);
    if track_w > 0 {
        draw_scroll_track(
            f,
            Rect::new(rows.x + row_width, rows.y, 1, rows.height),
            matches.len(),
            scroll_offset,
            list_height,
        );
    }

    for (visible_idx, (idx, path)) in matches
        .iter()
        .enumerate()
        .skip(scroll_offset)
        .take(list_height)
        .enumerate()
    {
        let is_sel = idx == selected;
        let is_local = idx < local_count;
        let bg = if is_sel { BG_SELECTED } else { BG };
        let (name, parent) = dir_parts(path);
        let is_pinned = app.pins.values().any(|p| Path::new(p) == path);

        let mut meta = Vec::new();
        if is_pinned {
            meta.push(Span::styled("◆ ", Style::default().fg(PIN).bg(bg)));
        }
        if is_local {
            meta.push(Span::styled(
                "local",
                Style::default()
                    .fg(if is_sel { ACCENT_BRIGHT } else { ACCENT })
                    .bg(bg),
            ));
        } else {
            meta.push(Span::styled("global", Style::default().fg(MUTED).bg(bg)));
        }
        let left_budget = (row_width as usize).saturating_sub(spans_width(&meta) + 1);

        let rail = if is_sel {
            Span::styled("▌ ", Style::default().fg(ACCENT).bg(bg))
        } else {
            Span::styled("  ", Style::default().bg(bg))
        };
        let name_base = if is_sel {
            Style::default()
                .fg(TEXT_BRIGHT)
                .bg(bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT).bg(bg)
        };
        let name_match = if is_sel {
            Style::default()
                .fg(ACCENT_BRIGHT)
                .bg(bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(ACCENT).bg(bg)
        };
        let mut left = vec![rail];
        left.extend(highlight_spans(&name, &name_query, name_base, name_match));
        let parent_budget = left_budget.saturating_sub(2 + name.chars().count() + 2);
        if !parent.is_empty() && parent_budget >= 2 {
            left.push(Span::styled("  ", Style::default().bg(bg)));
            left.push(Span::styled(
                truncate_text(&parent, parent_budget),
                Style::default().fg(MUTED).bg(bg),
            ));
        }

        let row = Rect::new(rows.x, rows.y + visible_idx as u16, row_width, 1);
        render_split_line(f, row, left, meta, bg);
    }

    rows
}

fn draw_hero(f: &mut Frame, area: Rect) {
    let lines = vec![
        Line::from(Span::styled(
            "◆",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Where do you want to go?",
            Style::default()
                .fg(TEXT_BRIGHT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Type to search  ·  @ for pins  ·  ./ for paths",
            Style::default().fg(MUTED),
        )),
    ];
    f.render_widget(
        Paragraph::new(lines)
            .style(Style::default().bg(BG))
            .alignment(Alignment::Center),
        area,
    );
}

fn recent_meta(visits: u64, last: u64) -> Vec<Span<'static>> {
    let mut meta = Vec::new();
    if visits > 0 {
        meta.push(Span::styled(
            format!("{} visits", visits),
            Style::default().fg(MUTED),
        ));
    }
    if last > 0 {
        if !meta.is_empty() {
            meta.push(Span::styled(" · ", Style::default().fg(GHOST)));
        }
        meta.push(Span::styled(
            time_ago_label(last),
            Style::default().fg(GHOST),
        ));
    }
    meta
}

pub fn draw_start_screen(f: &mut Frame, app: &App, area: Rect) {
    let entries: Vec<(String, f64, u64, u64)> = app
        .recent_entries()
        .into_iter()
        .map(|(path, score, visits, last)| (path.clone(), score, visits, last))
        .collect();
    if entries.is_empty() {
        draw_empty_state(
            f,
            area,
            "⌕",
            "Search your directories",
            "Type a folder name, @pin, or ./path to begin",
        );
        return;
    }

    let mut y = area.y;
    if area.height >= 10 {
        let hero = Rect::new(area.x, y, area.width, 3);
        draw_hero(f, hero);
        y += 4;
    }

    let remaining = area.height.saturating_sub(y.saturating_sub(area.y));
    if remaining == 0 {
        return;
    }
    let header = Rect::new(area.x, y, area.width, 1);
    draw_pane_header(
        f,
        header,
        ACCENT_DIM,
        "RECENT",
        Some(&entries.len().to_string()),
        true,
        vec![Span::styled("frecency ranked", Style::default().fg(GHOST))],
    );
    if remaining < 3 {
        return;
    }
    let rows = Rect::new(area.x, y + 2, area.width, remaining - 2);
    for (i, (path, _score, visits, last)) in entries.iter().take(rows.height as usize).enumerate() {
        let pb = PathBuf::from(path.as_str());
        let (name, parent) = dir_parts(&pb);
        let right = recent_meta(*visits, *last);
        let left_budget = (rows.width as usize).saturating_sub(spans_width(&right) + 1);
        let mut left = vec![
            Span::styled("  ", Style::default()),
            Span::styled(name.clone(), Style::default().fg(TEXT)),
        ];
        let parent_budget = left_budget.saturating_sub(2 + name.chars().count() + 2);
        if !parent.is_empty() && parent_budget >= 2 {
            left.push(Span::raw("  "));
            left.push(Span::styled(
                truncate_text(&parent, parent_budget),
                Style::default().fg(MUTED),
            ));
        }
        let row = Rect::new(rows.x, rows.y + i as u16, rows.width, 1);
        render_split_line(f, row, left, right, BG);
    }
}

pub fn draw_recents_sidebar(f: &mut Frame, app: &mut App, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let entries: Vec<(String, f64, u64, u64)> = app
        .recent_entries()
        .into_iter()
        .map(|(path, score, visits, last)| (path.clone(), score, visits, last))
        .collect();
    let focused = app.is_side_focused();

    let badge = entries.len().to_string();
    draw_pane_header(
        f,
        Rect::new(area.x, area.y, area.width, 1),
        ACCENT_DIM,
        "RECENT",
        Some(&badge),
        focused,
        vec![],
    );
    if area.height < 3 {
        return;
    }
    let rows = Rect::new(area.x, area.y + 2, area.width, area.height - 2);
    if entries.is_empty() {
        draw_empty_state(
            f,
            rows,
            "·",
            "No recent places",
            "Directories you jump to show up here",
        );
        return;
    }
    if matches!(app.side_pane(), Some(SidePane::Recents)) {
        app.clamp_side_selected();
        app.adjust_side_scroll(rows.height as usize);
    }
    let scroll_offset = app.side_scroll;
    let selected = app.side_selected;
    let list_height = rows.height as usize;
    let track_w = if entries.len() > list_height { 1 } else { 0 };
    let row_width = rows.width.saturating_sub(track_w);
    if track_w > 0 {
        draw_scroll_track(
            f,
            Rect::new(rows.x + row_width, rows.y, 1, rows.height),
            entries.len(),
            scroll_offset,
            list_height,
        );
    }
    for (visible_idx, (idx, (path, _score, _visits, last))) in entries
        .iter()
        .enumerate()
        .skip(scroll_offset)
        .take(list_height)
        .enumerate()
    {
        let is_sel = focused && idx == selected;
        let bg = if is_sel { BG_SELECTED } else { BG };
        let pb = PathBuf::from(path.as_str());
        let (name, parent) = dir_parts(&pb);
        let mut right = Vec::new();
        if *last > 0 {
            right.push(Span::styled(
                time_ago_label(*last),
                Style::default().fg(GHOST).bg(bg),
            ));
        }
        let left_budget = (row_width as usize).saturating_sub(spans_width(&right) + 1);
        let rail = if is_sel {
            Span::styled("▌ ", Style::default().fg(ACCENT).bg(bg))
        } else {
            Span::styled("  ", Style::default().bg(bg))
        };
        let name_style = if is_sel {
            Style::default()
                .fg(TEXT_BRIGHT)
                .bg(bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT_DIM).bg(bg)
        };
        let mut left = vec![rail, Span::styled(name.clone(), name_style)];
        let parent_budget = left_budget.saturating_sub(2 + name.chars().count() + 2);
        if !parent.is_empty() && parent_budget >= 2 {
            left.push(Span::raw("  "));
            left.push(Span::styled(
                truncate_text(&parent, parent_budget),
                Style::default().fg(GHOST).bg(bg),
            ));
        }
        let row = Rect::new(rows.x, rows.y + visible_idx as u16, row_width, 1);
        render_split_line(f, row, left, right, bg);
    }
}

pub fn draw_pins_sidebar(f: &mut Frame, app: &mut App, area: Rect, pins: &[(String, String)]) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let focused = app.is_side_focused();
    let badge = pins.len().to_string();
    draw_pane_header(
        f,
        Rect::new(area.x, area.y, area.width, 1),
        PIN,
        "PINS",
        Some(&badge),
        focused,
        vec![],
    );
    if area.height < 3 {
        return;
    }
    let rows = Rect::new(area.x, area.y + 2, area.width, area.height - 2);
    if rows.height == 0 || rows.width == 0 {
        return;
    }
    if pins.is_empty() {
        draw_empty_state(f, rows, "◆", "No pins", "ctrl+t pins a folder");
        return;
    }

    let rows_h = rows.height as usize;
    let per_page = (rows_h / 2).max(1);
    if matches!(app.side_pane(), Some(SidePane::Pins)) {
        app.clamp_side_selected();
        app.adjust_side_scroll(per_page);
    }
    let scroll_offset = app.side_scroll;
    let selected = app.side_selected;
    let track_w = if pins.len() > per_page { 1 } else { 0 };
    let row_width = rows.width.saturating_sub(track_w);
    if track_w > 0 {
        draw_scroll_track(
            f,
            Rect::new(rows.x + row_width, rows.y, 1, rows.height),
            pins.len(),
            scroll_offset,
            per_page,
        );
    }

    for (visible_idx, (idx, (name, path))) in pins
        .iter()
        .enumerate()
        .skip(scroll_offset)
        .take(per_page)
        .enumerate()
    {
        let y = rows.y + (visible_idx * 2) as u16;
        if y >= rows.y + rows.height {
            break;
        }
        let is_sel = focused && idx == selected;
        let bg = if is_sel { BG_SELECTED } else { BG };
        let pb = PathBuf::from(path.as_str());
        let (dir_name, _) = dir_parts(&pb);
        let rail = if is_sel {
            Span::styled("▌ ", Style::default().fg(ACCENT).bg(bg))
        } else {
            Span::styled("  ", Style::default().bg(bg))
        };
        let name_style = if is_sel {
            Style::default().fg(PIN).bg(bg).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(PIN).bg(bg)
        };
        render_split_line(
            f,
            Rect::new(rows.x, y, row_width, 1),
            vec![
                rail,
                Span::styled("◆ ", Style::default().fg(PIN).bg(bg)),
                Span::styled(format!("@{}", name), name_style),
            ],
            vec![],
            bg,
        );
        if rows_h > visible_idx * 2 + 1 {
            render_split_line(
                f,
                Rect::new(rows.x, y + 1, row_width, 1),
                vec![
                    Span::styled("  ", Style::default().bg(bg)),
                    Span::styled(
                        truncate_text(&dir_name, row_width.saturating_sub(4) as usize),
                        Style::default().fg(TEXT_DIM).bg(bg),
                    ),
                ],
                vec![],
                bg,
            );
        }
    }
}

pub fn draw_pins_full(f: &mut Frame, app: &mut App, area: Rect, pins: &[(String, String)]) -> Rect {
    if area.height == 0 {
        return area;
    }
    let mut right = Vec::new();
    if let Some(raw) = app.pin_query() {
        if !raw.is_empty() {
            right.push(Span::styled(format!("@{raw}"), Style::default().fg(PIN)));
        }
    }
    let badge = pins.len().to_string();
    let focused = !app.is_side_focused();
    draw_pane_header(
        f,
        Rect::new(area.x, area.y, area.width, 1),
        PIN,
        "PINS",
        Some(&badge),
        focused,
        right,
    );

    let rows = Rect::new(
        area.x,
        area.y + 2.min(area.height),
        area.width,
        area.height.saturating_sub(2),
    );
    if rows.height == 0 || rows.width == 0 {
        return rows;
    }

    if pins.is_empty() {
        let (title, subtitle) = if let Some(raw) = app.pin_query() {
            (
                format!("No pins match @{}", raw),
                "Try another name, or pin a folder with jump --pin NAME",
            )
        } else {
            (
                "No pins yet".to_string(),
                "Press ctrl+t in the TUI, or run jump --pin NAME",
            )
        };
        draw_empty_state(f, rows, "@", &title, subtitle);
        return rows;
    }

    let list_height = rows.height as usize;
    app.adjust_scroll(list_height);
    let scroll_offset = app.scroll_offset;
    let selected = app.selected;

    let track_w = if pins.len() > list_height { 1 } else { 0 };
    let row_width = rows.width.saturating_sub(track_w);
    if track_w > 0 {
        draw_scroll_track(
            f,
            Rect::new(rows.x + row_width, rows.y, 1, rows.height),
            pins.len(),
            scroll_offset,
            list_height,
        );
    }

    for (visible_idx, (idx, (name, path))) in pins
        .iter()
        .enumerate()
        .skip(scroll_offset)
        .take(list_height)
        .enumerate()
    {
        let is_sel = idx == selected;
        let bg = if is_sel { BG_SELECTED } else { BG };
        let pb = PathBuf::from(path.as_str());
        let short = shorten_path(&pb);
        let exists = pb.is_dir();
        let visits = app
            .frecency
            .get(path.as_str())
            .map(|s| s.visits)
            .unwrap_or(0);

        let rail = if is_sel {
            Span::styled("▌ ", Style::default().fg(ACCENT).bg(bg))
        } else {
            Span::styled("  ", Style::default().bg(bg))
        };
        let meta = if !exists {
            vec![Span::styled("missing", Style::default().fg(DANGER).bg(bg))]
        } else if visits > 0 {
            vec![Span::styled(
                format!("{} visits", visits),
                Style::default().fg(MUTED).bg(bg),
            )]
        } else {
            vec![]
        };
        let left_budget = (row_width as usize).saturating_sub(spans_width(&meta) + 1);
        let pin_label = format!("@{}", name);
        let path_budget = left_budget.saturating_sub(2 + 2 + pin_label.chars().count() + 2);
        let mut left = vec![
            rail,
            Span::styled("◆ ", Style::default().fg(PIN).bg(bg)),
            Span::styled(
                pin_label,
                Style::default().fg(PIN).bg(bg).add_modifier(Modifier::BOLD),
            ),
        ];
        if path_budget >= 2 {
            left.push(Span::styled("  ", Style::default().bg(bg)));
            left.push(Span::styled(
                truncate_text(&short, path_budget),
                Style::default().fg(TEXT_DIM).bg(bg),
            ));
        }

        let row = Rect::new(rows.x, rows.y + visible_idx as u16, row_width, 1);
        render_split_line(f, row, left, meta, bg);
    }

    rows
}

pub fn draw_explorer_panel(f: &mut Frame, app: &mut App, area: Rect) -> Rect {
    if area.height == 0 || area.width == 0 {
        return area;
    }
    let (total, dir) = match app.explorer.as_ref() {
        Some(exp) => (exp.entries.len(), exp.dir.clone()),
        None => return area,
    };
    let entries: Vec<_> = app.visible_entries().into_iter().cloned().collect();
    let filter = app.filter_text().trim().to_lowercase();

    let badge = if entries.is_empty() {
        None
    } else if filter.is_empty() {
        Some(total.to_string())
    } else {
        Some(format!("{}/{}", entries.len(), total))
    };

    let dir_short = shorten_path(&dir);
    let right = vec![Span::styled(
        truncate_text(&dir_short, area.width.saturating_sub(24) as usize),
        Style::default().fg(MUTED),
    )];
    draw_pane_header(
        f,
        Rect::new(area.x, area.y, area.width, 1),
        ACCENT,
        "EXPLORER",
        badge.as_deref(),
        true,
        right,
    );

    let rows = Rect::new(
        area.x,
        area.y + 2.min(area.height),
        area.width,
        area.height.saturating_sub(2),
    );
    if rows.height == 0 || rows.width == 0 {
        return rows;
    }
    if entries.is_empty() {
        if total == 0 {
            draw_empty_state(f, rows, "∅", "This folder is empty", "← goes back");
        } else {
            draw_empty_state(
                f,
                rows,
                "∅",
                "No files match",
                "Try another filter, or ← to go back",
            );
        }
        return rows;
    }

    let list_height = rows.height as usize;
    app.adjust_scroll(list_height);
    let scroll_offset = app.scroll_offset;
    let selected = app.selected;

    let track_w = if entries.len() > list_height { 1 } else { 0 };
    let row_width = rows.width.saturating_sub(track_w);
    if track_w > 0 {
        draw_scroll_track(
            f,
            Rect::new(rows.x + row_width, rows.y, 1, rows.height),
            entries.len(),
            scroll_offset,
            list_height,
        );
    }

    for (visible_idx, (idx, entry)) in entries
        .iter()
        .enumerate()
        .skip(scroll_offset)
        .take(list_height)
        .enumerate()
    {
        let is_sel = idx == selected;
        let bg = if is_sel { BG_SELECTED } else { BG };
        let name = entry
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| shorten_path(&entry.path));

        let rail = if is_sel {
            Span::styled("▌ ", Style::default().fg(ACCENT).bg(bg))
        } else {
            Span::styled("  ", Style::default().bg(bg))
        };
        let icon = if entry.is_dir {
            Span::styled(
                "▸ ",
                Style::default()
                    .fg(if is_sel { ACCENT_BRIGHT } else { ACCENT })
                    .bg(bg),
            )
        } else {
            Span::styled("· ", Style::default().fg(MUTED).bg(bg))
        };
        let name_base = if is_sel {
            Style::default()
                .fg(TEXT_BRIGHT)
                .bg(bg)
                .add_modifier(Modifier::BOLD)
        } else if entry.is_dir {
            Style::default().fg(TEXT).bg(bg)
        } else {
            Style::default().fg(TEXT_DIM).bg(bg)
        };
        let name_match = if is_sel {
            Style::default()
                .fg(ACCENT_BRIGHT)
                .bg(bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(ACCENT).bg(bg)
        };
        let mut left = vec![rail, icon];
        left.extend(highlight_spans(&name, &filter, name_base, name_match));
        if entry.is_dir {
            left.push(Span::styled("/", Style::default().fg(MUTED).bg(bg)));
        }
        let row = Rect::new(rows.x, rows.y + visible_idx as u16, row_width, 1);
        render_split_line(f, row, left, vec![], bg);
    }

    rows
}

pub fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    if let Some(confirm) = &app.delete_confirm {
        let trail_owned: Option<(String, ratatui::style::Color)> =
            if let Some(error) = &confirm.error {
                Some((error.clone(), DANGER))
            } else {
                Some(("cannot be undone".to_string(), GHOST))
            };
        let trail = trail_owned
            .as_ref()
            .map(|(text, color)| (text.as_str(), *color));
        draw_hint_bar(
            f,
            area,
            &[
                Hint {
                    key: "y",
                    label: "delete",
                },
                Hint {
                    key: "n / esc",
                    label: "cancel",
                },
            ],
            trail,
        );
        return;
    }
    if let Some(prompt) = &app.create {
        let trail_owned: Option<(String, ratatui::style::Color)> =
            if let Some(error) = &prompt.error {
                Some((error.clone(), DANGER))
            } else if let Some(status) = &app.status {
                Some((status.clone(), ACCENT_BRIGHT))
            } else {
                app.explorer
                    .as_ref()
                    .map(|exp| (format!("in {}", shorten_path(&exp.dir)), MUTED))
            };
        let trail = trail_owned
            .as_ref()
            .map(|(text, color)| (text.as_str(), *color));
        draw_hint_bar(
            f,
            area,
            &[
                Hint {
                    key: "⏎",
                    label: "create",
                },
                Hint {
                    key: "esc",
                    label: "cancel",
                },
                Hint {
                    key: "←→",
                    label: "cursor",
                },
                Hint {
                    key: "^u",
                    label: "clear",
                },
            ],
            trail,
        );
        return;
    }

    let trail_owned: Option<(String, ratatui::style::Color)> = if let Some(status) = &app.status {
        Some((status.clone(), ACCENT_BRIGHT))
    } else {
        app.focused_target()
            .map(|p| (format!("→ {}", shorten_path(&p)), MUTED))
    };

    let trail = trail_owned
        .as_ref()
        .map(|(text, color)| (text.as_str(), *color));
    if app.is_explorer() {
        draw_hint_bar(
            f,
            area,
            &[
                Hint {
                    key: "↑↓",
                    label: "move",
                },
                Hint {
                    key: "→",
                    label: "open",
                },
                Hint {
                    key: "←",
                    label: "back",
                },
                Hint {
                    key: "⏎",
                    label: "jump",
                },
                Hint {
                    key: "^f",
                    label: "file",
                },
                Hint {
                    key: "^d",
                    label: "folder",
                },
                Hint {
                    key: "^x",
                    label: "delete",
                },
                Hint {
                    key: "esc",
                    label: "cancel",
                },
            ],
            trail,
        );
        return;
    }
    let mut hints = vec![
        Hint {
            key: "↑↓",
            label: "move",
        },
        Hint {
            key: "→",
            label: "browse",
        },
        Hint {
            key: "⏎",
            label: "jump",
        },
        Hint {
            key: "^t",
            label: "pin",
        },
        Hint {
            key: "^g",
            label: "scope",
        },
        Hint {
            key: "^u",
            label: "clear",
        },
        Hint {
            key: "esc",
            label: "close",
        },
    ];
    if app.has_side_pane() {
        hints.insert(
            1,
            Hint {
                key: "^←→",
                label: "focus",
            },
        );
    }
    draw_hint_bar(f, area, &hints, trail);
}

pub fn draw_jump_flash(f: &mut Frame, target: &Path) {
    let short = shorten_path(target);
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| short.clone());
    draw_jump_success(f, f.area(), &name, &short);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlight_mask_prefers_substring_then_fuzzy() {
        assert_eq!(
            highlight_mask("nexxupp-web", "web"),
            vec![false, false, false, false, false, false, false, false, true, true, true]
        );
        let fuzzy = highlight_mask("nexxupp-backend", "nxb");
        assert_eq!(fuzzy.iter().filter(|m| **m).count(), 3);
        assert!(fuzzy[0] && fuzzy[2] && fuzzy[8]);
        assert!(highlight_mask("alpha", "zzz").iter().all(|m| !*m));
        assert!(highlight_mask("alpha", "").iter().all(|m| !*m));
    }
}
