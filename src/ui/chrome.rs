// src/ui/chrome.rs — Midnight design system primitives

use ratatui::{
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::*;

pub const MAX_CONTENT_WIDTH: u16 = 104;

pub struct Hint<'a> {
    pub key: &'a str,
    pub label: &'a str,
}

pub fn clear(f: &mut Frame, area: Rect) {
    f.render_widget(Block::default().style(Style::default().bg(BG)), area);
}

/// Center the interface in a calm, fixed-width column on wide terminals.
pub fn content_shell(area: Rect) -> Rect {
    let width = area.width.min(MAX_CONTENT_WIDTH);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let pad = if width > 48 { 2 } else { 1 };
    Rect::new(x + pad, area.y, width.saturating_sub(pad * 2), area.height)
}

pub fn spinner(tick: u64) -> &'static str {
    const F: [&str; 8] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"];
    F[(tick as usize) % F.len()]
}

pub fn cursor_blink() -> bool {
    (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_millis()
        / 530)
        .is_multiple_of(2)
}

pub fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|s| s.content.chars().count()).sum()
}

pub fn truncate_text(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

pub fn draw_box(f: &mut Frame, area: Rect, fill: Color, border: Color) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border))
        .style(Style::default().bg(fill));
    f.render_widget(block, area);
}

/// Render a single row with left content clipped safely away from right-aligned meta.
pub fn render_split_line(
    f: &mut Frame,
    area: Rect,
    left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    bg: Color,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    f.render_widget(Block::default().style(Style::default().bg(bg)), area);

    let right_w = spans_width(&right);
    let left_w = if right.is_empty() {
        area.width as usize
    } else {
        (area.width as usize).saturating_sub(right_w + 1)
    };

    if left_w > 0 {
        let left_rect = Rect::new(area.x, area.y, left_w as u16, 1);
        f.render_widget(
            Paragraph::new(Line::from(left)).style(Style::default().bg(bg)),
            left_rect,
        );
    }
    if right_w > 0 && right_w <= area.width as usize {
        let right_rect = Rect::new(
            area.x + area.width - right_w as u16,
            area.y,
            right_w as u16,
            1,
        );
        f.render_widget(
            Paragraph::new(Line::from(right))
                .style(Style::default().bg(bg))
                .alignment(Alignment::Right),
            right_rect,
        );
    }
}

pub fn draw_top_bar(f: &mut Frame, area: Rect, section: &str, right: &str) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let right_text = truncate_text(right, 24);
    let right_w = right_text.chars().count();
    let show_right = right_w > 0 && area.width as usize >= right_w + 20;
    let left_budget = if show_right {
        area.width as usize - right_w - 3
    } else {
        area.width as usize
    };

    let brand = " jump ";
    let brand_w = brand.chars().count();
    let section_budget = left_budget.saturating_sub(brand_w + 2);
    let section_text = truncate_text(section, section_budget);

    let left = vec![
        Span::styled(
            brand,
            Style::default()
                .fg(BG)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(section_text, Style::default().fg(TEXT_DIM)),
    ];
    let right_spans = if show_right {
        vec![Span::styled(right_text, Style::default().fg(GHOST))]
    } else {
        vec![]
    };
    render_split_line(f, area, left, right_spans, BG);
}

pub fn draw_vertical_rule(f: &mut Frame, area: Rect) {
    for y in 0..area.height {
        f.render_widget(
            Paragraph::new(Span::styled("│", Style::default().fg(BORDER))),
            Rect::new(area.x, area.y + y, 1, 1),
        );
    }
}

pub fn draw_pane_header(
    f: &mut Frame,
    area: Rect,
    dot: Color,
    title: &str,
    badge: Option<&str>,
    focused: bool,
    right: Vec<Span<'static>>,
) {
    let title_color = if focused { TEXT_BRIGHT } else { TEXT_DIM };
    let mut left = vec![
        Span::styled("●", Style::default().fg(dot)),
        Span::raw(" "),
        Span::styled(
            title.to_uppercase(),
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(b) = badge {
        left.push(Span::raw(" "));
        left.push(Span::styled(
            format!(" {} ", b),
            Style::default().fg(TEXT_DIM).bg(BG_CARD),
        ));
    }
    render_split_line(f, area, left, right, BG);
}

pub fn draw_hint_bar(f: &mut Frame, area: Rect, hints: &[Hint], trail: Option<(&str, Color)>) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let sep_w = 1usize;
    let total_hints: usize = hints
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let own = h.key.chars().count() + 2 + 1 + h.label.chars().count();
            own + if i == 0 { 0 } else { sep_w }
        })
        .sum();

    let mut trail_owned: Option<(String, Color)> = None;
    if let Some((text, color)) = trail {
        let room = (area.width as usize).saturating_sub(total_hints + 2);
        if room >= 12 {
            trail_owned = Some((truncate_text(text, room), color));
        }
    }
    let trail_w = trail_owned
        .as_ref()
        .map(|(t, _)| t.chars().count())
        .unwrap_or(0);
    let left_w = area.width.saturating_sub((trail_w + 2) as u16);

    let mut left_spans: Vec<Span> = Vec::new();
    let mut used = 0usize;
    for (i, hint) in hints.iter().enumerate() {
        let item_w = hint.key.chars().count() + 2 + 1 + hint.label.chars().count();
        let sep = if i == 0 { 0 } else { sep_w };
        if used + sep + item_w > left_w as usize {
            break;
        }
        if i > 0 {
            left_spans.push(Span::raw(" "));
            used += sep_w;
        }
        left_spans.push(Span::styled(
            format!(" {} ", hint.key),
            Style::default().fg(TEXT_DIM).bg(BG_CARD),
        ));
        left_spans.push(Span::raw(" "));
        left_spans.push(Span::styled(hint.label, Style::default().fg(MUTED)));
        used += item_w;
    }

    if left_w > 0 {
        f.render_widget(
            Paragraph::new(Line::from(left_spans)).style(Style::default().bg(BG)),
            Rect::new(area.x, area.y, left_w, 1),
        );
    }
    if let Some((text, color)) = trail_owned {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(text, Style::default().fg(color))))
                .style(Style::default().bg(BG))
                .alignment(Alignment::Right),
            Rect::new(
                area.x + area.width - trail_w as u16,
                area.y,
                trail_w as u16,
                1,
            ),
        );
    }
}

pub fn draw_empty_state(f: &mut Frame, area: Rect, glyph: &str, title: &str, subtitle: &str) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let mut lines: Vec<Line> = Vec::new();
    if area.height >= 4 {
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled(
        glyph.to_string(),
        Style::default().fg(ACCENT_DIM).add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        truncate_text(title, area.width.saturating_sub(2) as usize),
        Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
    )));
    if area.height >= 3 {
        lines.push(Line::from(Span::styled(
            truncate_text(subtitle, area.width.saturating_sub(2) as usize),
            Style::default().fg(MUTED),
        )));
    }

    let content_h = lines.len() as u16;
    let y = area.y + area.height.saturating_sub(content_h) / 2;
    let rect = Rect::new(area.x, y, area.width, content_h.min(area.height));
    f.render_widget(
        Paragraph::new(lines)
            .style(Style::default().bg(BG))
            .alignment(Alignment::Center),
        rect,
    );
}

pub fn draw_scroll_track(
    f: &mut Frame,
    track: Rect,
    total: usize,
    scroll_offset: usize,
    visible: usize,
) {
    if total <= visible || track.height == 0 {
        return;
    }
    let th = track.height as f64;
    let thumb = ((visible as f64 / total as f64) * th).max(1.0) as u16;
    let top = ((scroll_offset as f64 / total as f64) * th) as u16;

    for y in 0..track.height {
        let active = y >= top && y < top.saturating_add(thumb);
        let (ch, color) = if active {
            ("┃", ACCENT_DIM)
        } else {
            ("│", BORDER)
        };
        f.render_widget(
            Paragraph::new(Span::styled(ch, Style::default().fg(color))),
            Rect::new(track.x, track.y + y, 1, 1),
        );
    }
}

pub fn draw_jump_success(f: &mut Frame, area: Rect, name: &str, path: &str) {
    clear(f, area);
    if area.width < 16 || area.height < 5 {
        f.render_widget(
            Paragraph::new(Line::from(format!("→ {}", name)))
                .style(Style::default().fg(ACCENT_BRIGHT).bg(BG))
                .alignment(Alignment::Center),
            area,
        );
        return;
    }

    let card_w = 64u16.min(area.width.saturating_sub(4)).max(16);
    let card_h = 7u16.min(area.height.saturating_sub(2)).max(5);
    let x = area.x + (area.width.saturating_sub(card_w)) / 2;
    let y = area.y + (area.height.saturating_sub(card_h)) / 2;
    let card = Rect::new(x, y, card_w, card_h);
    draw_box(f, card, BG_SURFACE, BORDER_BRIGHT);

    let inner_w = card_w.saturating_sub(6) as usize;
    let lines = vec![
        Line::from(vec![
            Span::styled(
                " ✓ ",
                Style::default()
                    .fg(BG)
                    .bg(SUCCESS)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  JUMPING TO",
                Style::default().fg(GHOST).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            truncate_text(name, inner_w),
            Style::default()
                .fg(TEXT_BRIGHT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            truncate_text(path, inner_w),
            Style::default().fg(MUTED),
        )),
    ];

    f.render_widget(
        Paragraph::new(lines),
        Rect::new(
            card.x + 3,
            card.y + 1,
            card.width.saturating_sub(6),
            card.height.saturating_sub(2),
        ),
    );
}
