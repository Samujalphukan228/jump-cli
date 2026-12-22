// src/ui/draw.rs

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::App;
use crate::ui::chrome::{clear, content_shell, draw_top_bar, draw_vertical_rule, spinner};
use crate::ui::components::*;
use crate::utils::shorten_path;

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    clear(f, area);

    app.clamp_selected();
    app.clamp_side_selected();
    app.layout.side = Rect::default();
    app.layout.side_row_height = 1;
    let shell = content_shell(area);
    if shell.width < 20 || shell.height < 6 {
        draw_minimal(f, app, shell);
        return;
    }

    let compact = shell.height < 12;
    let chunks = if compact {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(3),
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
                Constraint::Length(3),
                Constraint::Length(1),
                Constraint::Min(4),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .split(shell)
    };
    let (top_i, search_i, content_i, footer_i) = if compact { (0, 1, 2, 3) } else { (0, 2, 4, 6) };

    let cwd = std::env::current_dir()
        .ok()
        .map(|p| shorten_path(&p))
        .unwrap_or_else(|| "~".to_string());
    draw_top_bar(
        f,
        chunks[top_i],
        &cwd,
        concat!("v", env!("CARGO_PKG_VERSION")),
    );

    app.layout.search = chunks[search_i];
    app.layout.search_text_x = chunks[search_i].x + 5;
    draw_search_bar(f, app, chunks[search_i]);

    let content = chunks[content_i];
    let pins: Vec<(String, String)> = app
        .matching_pins()
        .into_iter()
        .map(|(name, path)| (name.clone(), path.clone()))
        .collect();

    if app.is_explorer() {
        app.layout.list = draw_explorer_panel(f, app, content);
    } else if app.is_pin_view() {
        if app.input.is_empty() && !pins.is_empty() && content.width >= 82 {
            let side_w = ((content.width as u32 * 34 / 100) as u16).clamp(26, 34);
            let gap = 3u16;
            let main_w = content.width.saturating_sub(side_w + gap);
            let main_rect = Rect::new(content.x, content.y, main_w, content.height);
            let gap_rect = Rect::new(content.x + main_w, content.y, gap, content.height);
            let side_rect = Rect::new(gap_rect.x + gap, content.y, side_w, content.height);

            app.layout.list = draw_pins_full(f, app, main_rect, &pins);
            draw_vertical_rule(f, Rect::new(gap_rect.x + 1, gap_rect.y, 1, gap_rect.height));
            draw_recents_sidebar(f, app, side_rect);
            app.layout.side = Rect::new(
                side_rect.x,
                side_rect.y + 2.min(side_rect.height),
                side_rect.width,
                side_rect.height.saturating_sub(2),
            );
            app.layout.side_row_height = 1;
        } else {
            app.layout.list = draw_pins_full(f, app, content, &pins);
        }
    } else if app.input.is_empty() && app.results.matches.is_empty() {
        draw_start_screen(f, app, content);
        app.layout.list = Rect::default();
    } else {
        let has_matches = !app.results.matches.is_empty();
        if !pins.is_empty() && has_matches && content.width >= 76 {
            let side_w = ((content.width as u32 * 25 / 100) as u16).clamp(20, 28);
            let gap = 3u16;
            let right_w = content.width.saturating_sub(side_w + gap);
            let side_rect = Rect::new(content.x, content.y, side_w, content.height);
            let gap_rect = Rect::new(content.x + side_w, content.y, gap, content.height);
            let right_rect = Rect::new(gap_rect.x + gap, content.y, right_w, content.height);

            draw_pins_sidebar(f, app, side_rect, &pins);
            draw_vertical_rule(f, Rect::new(gap_rect.x + 1, gap_rect.y, 1, gap_rect.height));
            app.layout.side = Rect::new(
                side_rect.x,
                side_rect.y + 2.min(side_rect.height),
                side_rect.width,
                side_rect.height.saturating_sub(2),
            );
            app.layout.side_row_height = 2;
            app.layout.list = draw_matches_panel(f, app, right_rect);
        } else {
            app.layout.list = draw_matches_panel(f, app, content);
        }
    }

    draw_footer(f, app, chunks[footer_i]);
}

fn draw_minimal(f: &mut Frame, app: &App, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    if area.height >= 3 {
        let search = Rect::new(area.x, area.y, area.width, 3);
        draw_search_bar(f, app, search);
    } else {
        let status = if app.results.searching {
            spinner(app.results.tick)
        } else {
            "❯"
        };
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    format!("{} ", status),
                    Style::default().fg(crate::config::ACCENT),
                ),
                Span::styled(
                    app.input.clone(),
                    Style::default().fg(crate::config::TEXT_BRIGHT),
                ),
            ]))
            .style(Style::default().bg(crate::config::BG)),
            area,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::SearchResults;
    use crate::store::VisitStats;
    use ratatui::{backend::TestBackend, Terminal};
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn sample_app(query: &str) -> App {
        let mut pins = HashMap::new();
        pins.insert(
            "frontend".into(),
            "/home/samujal/Desktop/code/nexxupp/web-apps/nexxupp-web".into(),
        );
        pins.insert(
            "backend".into(),
            "/home/samujal/Desktop/code/nexxupp/backend".into(),
        );
        let mut frecency = HashMap::new();
        for path in [
            "/home/samujal/Desktop/code/nexxupp/web-apps/nexxupp-web",
            "/home/samujal/Desktop/code/nexxupp/backend",
            "/tmp/other-web",
        ] {
            frecency.insert(
                path.to_string(),
                VisitStats {
                    visits: 8,
                    last: 1_800_000_000,
                },
            );
        }
        let mut app = App::new(query, pins, frecency, true);
        if !query.is_empty() {
            app.results = SearchResults {
                query: query.into(),
                matches: vec![
                    PathBuf::from("/home/samujal/Desktop/code/nexxupp/web-apps/nexxupp-web"),
                    PathBuf::from("/home/samujal/Desktop/code/nexxupp/backend"),
                    PathBuf::from("/tmp/other-web"),
                ],
                local_count: 2,
                searching: false,
                tick: 0,
            };
        }
        app
    }

    #[test]
    fn draws_results_and_tracks_hit_areas() {
        let mut app = sample_app("web");
        let mut term = Terminal::new(TestBackend::new(100, 26)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert_eq!(app.layout.search.height, 3);
        assert!(app.layout.list.height > 0);
        assert!(app.layout.side.height > 0);
        let side_y = app.layout.side.y;
        assert_eq!(
            app.layout
                .side_row_at(app.layout.side.x + 1, side_y, app.side_scroll),
            Some(0)
        );
        assert_eq!(
            app.layout
                .side_row_at(app.layout.side.x + 1, side_y + 1, app.side_scroll),
            Some(0)
        );
        assert_eq!(
            app.layout
                .side_row_at(app.layout.side.x + 1, side_y + 2, app.side_scroll),
            Some(1)
        );
        assert_eq!(
            app.layout.cursor_at_search_click(
                app.layout.search_text_x + 2,
                app.layout.search.y + 1,
                3
            ),
            Some(2)
        );
        assert_eq!(
            app.layout
                .row_at(app.layout.list.x + 1, app.layout.list.y, 0),
            Some(0)
        );

        // Narrow layout hides the pins sidebar but remains drawable.
        let mut narrow = Terminal::new(TestBackend::new(70, 20)).unwrap();
        narrow.draw(|f| draw(f, &mut app)).unwrap();
    }

    #[test]
    fn draws_explorer_listing_filter_and_empty_states() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "jump-draw-explorer-{}-{}",
            std::process::id(),
            nanos
        ));
        let project = root.join("nexxupp");
        std::fs::create_dir_all(project.join("web-app")).unwrap();
        std::fs::write(project.join("readme.md"), "hi").unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();

        let mut app = App::new("", HashMap::new(), HashMap::new(), true);
        app.input = "nex".into();
        app.cursor = 3;
        app.results = SearchResults {
            query: "nex".into(),
            matches: vec![project.clone()],
            local_count: 1,
            searching: false,
            tick: 0,
        };

        let mut term = Terminal::new(TestBackend::new(100, 26)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(app.enter_selected());
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(app.layout.list.height > 0);

        // Inline create prompt renders over the explorer listing.
        assert!(app.open_create_prompt(crate::app::CreateKind::File));
        app.insert_char('x');
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(app.cancel_create_prompt());

        // Delete confirmation renders over the explorer listing.
        assert!(app.open_delete_confirm());
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(app.cancel_delete_confirm());

        // Filter with no matches.
        for ch in "zzz".chars() {
            app.insert_char(ch);
        }
        term.draw(|f| draw(f, &mut app)).unwrap();

        // Empty folder explorer.
        app.navigate_up();
        app.input.clear();
        app.selected = 0;
        app.results.matches = vec![root.join("empty")];
        assert!(app.enter_selected());
        assert_eq!(app.explorer.as_ref().unwrap().dir, root.join("empty"));
        term.draw(|f| draw(f, &mut app)).unwrap();

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn draws_start_pin_and_empty_states() {
        let mut app = sample_app("");
        let mut term = Terminal::new(TestBackend::new(100, 26)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();

        let mut pin_app = sample_app("@f");
        pin_app.results = SearchResults::default();
        term.draw(|f| draw(f, &mut pin_app)).unwrap();

        let mut empty = sample_app("zzzz");
        empty.results = SearchResults {
            query: "zzzz".into(),
            matches: vec![],
            local_count: 0,
            searching: false,
            tick: 0,
        };
        term.draw(|f| draw(f, &mut empty)).unwrap();
    }

    #[test]
    fn recents_sidebar_scrolls_when_focused() {
        let mut pins = HashMap::new();
        pins.insert("home".to_string(), "/tmp".to_string());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut frecency = HashMap::new();
        for i in 0..20u64 {
            frecency.insert(
                format!("/tmp/recent-{}", i),
                VisitStats {
                    visits: 20 - i,
                    last: now,
                },
            );
        }
        let mut app = App::new("", pins, frecency, true);
        let mut term = Terminal::new(TestBackend::new(100, 12)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(app.has_side_pane());
        assert!(app.layout.side.height > 0);

        assert!(app.focus_right());
        for _ in 0..8 {
            app.move_down();
        }
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(app.side_scroll > 0);

        // The main pins pane still has its own independent state.
        assert_eq!(app.selected, 0);
        assert_eq!(app.side_selected, 8);
    }
}
