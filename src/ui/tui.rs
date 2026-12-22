// src/ui/tui.rs

use crossterm::event::{
    self, Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::app::{App, CreateKind, PaneFocus, SearchResults};
use crate::search::{merge_local_first, search_streaming, search_with_cancel, SearchOptions};
use crate::store::{Store, VisitStats};
use crate::ui::components::draw_jump_flash;
use crate::ui::draw::draw;
use crate::ui::helpers::{tui_init, tui_restore};

struct SearchJob {
    query: String,
    roots: Vec<PathBuf>,
    cwd: PathBuf,
    local_opts: SearchOptions,
    global_opts: SearchOptions,
    frecency: HashMap<String, VisitStats>,
    tx: Arc<Mutex<Option<SearchResults>>>,
    gen: u64,
    gc: Arc<AtomicU64>,
}

fn spawn_search(job: SearchJob) {
    let SearchJob {
        query,
        roots,
        cwd,
        local_opts,
        global_opts,
        frecency,
        tx,
        gen,
        gc,
    } = job;
    thread::spawn(move || {
        let cancelled = || gc.load(Ordering::Relaxed) != gen;
        let cwd_is_root = roots.iter().any(|r| r == &cwd);
        let local = if cwd_is_root || local_opts.max_depth == 0 {
            vec![]
        } else {
            search_with_cancel(&cwd, &query, &local_opts, &frecency, Some(&cancelled))
        };
        if cancelled() {
            return;
        }
        let lc = local.len();
        *tx.lock().unwrap() = Some(SearchResults {
            query: query.clone(),
            matches: local.clone(),
            local_count: lc,
            searching: true,
            tick: 2,
        });
        let ls: HashSet<PathBuf> = local.iter().cloned().collect();
        let mut accumulated: Vec<PathBuf> = Vec::new();
        for root in &roots {
            if cancelled() {
                return;
            }
            let root_results = search_streaming(
                root,
                &query,
                &global_opts,
                &frecency,
                Some(&cancelled),
                |snapshot| {
                    if cancelled() {
                        return;
                    }
                    let mut combined = accumulated.clone();
                    combined.extend(snapshot.iter().filter(|p| !ls.contains(*p)).cloned());
                    let all = merge_local_first(local.clone(), combined, &query, &frecency);
                    if let Ok(mut guard) = tx.lock() {
                        *guard = Some(SearchResults {
                            query: query.clone(),
                            matches: all,
                            local_count: lc,
                            searching: true,
                            tick: 2,
                        });
                    }
                },
            );
            accumulated.extend(root_results.into_iter().filter(|p| !ls.contains(p)));
        }
        if cancelled() {
            return;
        }
        let all = merge_local_first(local, accumulated, &query, &frecency);
        *tx.lock().unwrap() = Some(SearchResults {
            query,
            matches: all,
            local_count: lc,
            searching: false,
            tick: 0,
        });
    });
}

fn sanitize_pin_name(path: &std::path::Path) -> String {
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("dir")
        .to_lowercase();
    let mut out = String::new();
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "dir".to_string()
    } else {
        trimmed
    }
}

fn toggle_pin(app: &mut App) -> String {
    let target = match resolve_selection(app) {
        Some(p) => p.canonicalize().unwrap_or(p),
        None => return "nothing selected to pin".to_string(),
    };
    let existing = app.pins.iter().find_map(|(name, path)| {
        let p = PathBuf::from(path);
        let same = p == target || p.canonicalize().ok() == Some(target.clone());
        if same {
            Some(name.clone())
        } else {
            None
        }
    });
    if let Some(name) = existing {
        Store::update(|disk| {
            disk.pins.remove(&name);
        });
        app.pins = Store::load().pins;
        return format!("unpinned @{}", name);
    }
    let base = sanitize_pin_name(&target);
    let mut name = base.clone();
    let mut suffix = 2;
    while app.pins.contains_key(&name) {
        name = format!("{}-{}", base, suffix);
        suffix += 1;
    }
    let canonical = target.to_string_lossy().to_string();
    let pin_name = name.clone();
    Store::update(|disk| {
        disk.pins.insert(pin_name.clone(), canonical.clone());
    });
    app.pins = Store::load().pins;
    format!("pinned @{}", name)
}

fn resolve_selection(app: &App) -> Option<PathBuf> {
    app.focused_target()
}

pub fn run_tui(
    initial_query: Option<String>,
    roots: Vec<PathBuf>,
    local_opts: SearchOptions,
    global_opts: SearchOptions,
    initial_local: bool,
    store: &Store,
) -> std::io::Result<Option<PathBuf>> {
    let mut terminal = tui_init()?;
    let cwd = std::env::current_dir()
        .unwrap_or_else(|_| roots.first().cloned().unwrap_or_else(|| PathBuf::from(".")));
    let mut app = App::new(
        initial_query.as_deref().unwrap_or(""),
        store.pins.clone(),
        store.frecency.clone(),
        initial_local,
    );

    let slot: Arc<Mutex<Option<SearchResults>>> = Arc::new(Mutex::new(None));
    let gc: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

    if !app.input.is_empty() && !app.is_pin_mode() && !app.is_explorer() {
        app.results.searching = true;
        let g = gc.fetch_add(1, Ordering::SeqCst) + 1;
        let mut spawn_local = local_opts.clone();
        if !app.local_enabled {
            spawn_local.max_depth = 0;
        }
        spawn_search(SearchJob {
            query: app.input.clone(),
            roots: roots.clone(),
            cwd: cwd.clone(),
            local_opts: spawn_local,
            global_opts: global_opts.clone(),
            frecency: store.frecency.clone(),
            tx: Arc::clone(&slot),
            gen: g,
            gc: Arc::clone(&gc),
        });
    }

    let mut last_key = Instant::now();
    let debounce = Duration::from_millis(120);
    let mut pending = false;
    let mut tick: u64 = 0;
    let mut last_click: Option<(Instant, u16, u16, usize)> = None;

    let result = loop {
        {
            let mut s = slot.lock().unwrap();
            if let Some(nr) = s.take() {
                if nr.query == app.input && !app.is_explorer() {
                    app.results = nr;
                    app.clamp_selected();
                }
            }
        }

        tick += 1;
        app.results.tick = tick;
        terminal.draw(|f| draw(f, &mut app))?;

        if pending && last_key.elapsed() >= debounce {
            pending = false;
            if app.is_explorer() {
                // Explorer filtering is synchronous over the cached child listing.
                app.clamp_selected();
            } else if app.input.is_empty() || app.is_pin_mode() {
                app.results = SearchResults::default();
            } else {
                app.results.searching = true;
                let g = gc.fetch_add(1, Ordering::SeqCst) + 1;
                let mut spawn_local = local_opts.clone();
                if !app.local_enabled {
                    spawn_local.max_depth = 0;
                }
                spawn_search(SearchJob {
                    query: app.input.clone(),
                    roots: roots.clone(),
                    cwd: cwd.clone(),
                    local_opts: spawn_local,
                    global_opts: global_opts.clone(),
                    frecency: store.frecency.clone(),
                    tx: Arc::clone(&slot),
                    gen: g,
                    gc: Arc::clone(&gc),
                });
            }
        }

        if event::poll(Duration::from_millis(30))? {
            match event::read()? {
                Event::Mouse(mouse) => {
                    if let Some(target) = handle_mouse(&mut app, mouse, &mut last_click) {
                        terminal.draw(|f| draw_jump_flash(f, &target))?;
                        std::thread::sleep(Duration::from_millis(120));
                        break Some(target);
                    }
                }
                Event::Key(key) => {
                    app.status = None;
                    if app.is_delete_confirm() {
                        match key.code {
                            KeyCode::Esc => {
                                app.cancel_delete_confirm();
                            }
                            KeyCode::Char(c)
                                if (key.modifiers == KeyModifiers::NONE
                                    || key.modifiers == KeyModifiers::SHIFT)
                                    && matches!(c, 'y' | 'Y') =>
                            {
                                app.confirm_delete();
                            }
                            KeyCode::Char(c)
                                if (key.modifiers == KeyModifiers::NONE
                                    || key.modifiers == KeyModifiers::SHIFT)
                                    && matches!(c, 'n' | 'N') =>
                            {
                                app.cancel_delete_confirm();
                            }
                            _ => {}
                        }
                        continue;
                    }
                    if app.is_create_prompt() {
                        let mut changed = false;
                        match key.code {
                            KeyCode::Esc => {
                                app.cancel_create_prompt();
                            }
                            KeyCode::Enter => {
                                app.submit_create_prompt();
                            }
                            KeyCode::Backspace => {
                                app.backspace();
                                changed = true;
                            }
                            KeyCode::Delete if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                app.delete_word_forward();
                                changed = true;
                            }
                            KeyCode::Delete => {
                                app.delete_char();
                                changed = true;
                            }
                            KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::ALT) => {
                                app.delete_word_forward();
                                changed = true;
                            }
                            KeyCode::Left if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                app.cursor_word_left()
                            }
                            KeyCode::Right if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                app.cursor_word_right()
                            }
                            KeyCode::Left => app.cursor_left(),
                            KeyCode::Right => app.cursor_right(),
                            KeyCode::Home => app.cursor = 0,
                            KeyCode::End => app.cursor = app.input.len(),
                            KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                app.cursor = 0
                            }
                            KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                app.cursor = app.input.len()
                            }
                            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                app.input.clear();
                                app.cursor = 0;
                                changed = true;
                            }
                            KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                app.delete_word();
                                changed = true;
                            }
                            KeyCode::Char(c)
                                if key.modifiers == KeyModifiers::NONE
                                    || key.modifiers == KeyModifiers::SHIFT =>
                            {
                                app.insert_char(c);
                                changed = true;
                            }
                            _ => {}
                        }
                        if changed {
                            if let Some(prompt) = app.create.as_mut() {
                                prompt.error = None;
                            }
                        }
                        continue;
                    }
                    match key.code {
                        KeyCode::Esc => break None,
                        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            break None
                        }

                        KeyCode::Enter => {
                            if let Some(t) = resolve_selection(&app) {
                                terminal.draw(|f| draw_jump_flash(f, &t))?;
                                std::thread::sleep(Duration::from_millis(150));
                                break Some(t);
                            }
                        }

                        KeyCode::Up => app.move_up(),
                        KeyCode::Down => app.move_down(),
                        KeyCode::PageUp => app.page_up(10),
                        KeyCode::PageDown => app.page_down(10),
                        KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.move_up()
                        }
                        KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.move_down()
                        }
                        KeyCode::Char('n') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.move_down()
                        }
                        KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.move_up()
                        }

                        KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.clear_input();
                            pending = true;
                            last_key = Instant::now();
                        }
                        KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.delete_word();
                            pending = true;
                            last_key = Instant::now();
                        }
                        KeyCode::Backspace => {
                            app.backspace();
                            pending = true;
                            last_key = Instant::now();
                        }
                        KeyCode::Delete if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.delete_word_forward();
                            pending = true;
                            last_key = Instant::now();
                        }
                        KeyCode::Delete => {
                            app.delete_char();
                            pending = true;
                            last_key = Instant::now();
                        }
                        KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::ALT) => {
                            app.delete_word_forward();
                            pending = true;
                            last_key = Instant::now();
                        }
                        KeyCode::Left if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            if app.has_side_pane() {
                                app.focus_left();
                            } else {
                                app.cursor_word_left()
                            }
                        }
                        KeyCode::Right if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            if app.has_side_pane() {
                                app.focus_right();
                            } else {
                                app.cursor_word_right()
                            }
                        }
                        KeyCode::Tab => {
                            if app.complete_selected() {
                                pending = true;
                                last_key = Instant::now();
                            }
                        }
                        // Bare arrows browse the filesystem: → enters the
                        // selected folder, ← goes back up a level. Text cursor
                        // movement lives on Ctrl+←/→, Home and End.
                        KeyCode::Right => {
                            if app.enter_selected() {
                                pending = false;
                                gc.fetch_add(1, Ordering::SeqCst);
                                slot.lock().unwrap().take();
                            }
                        }
                        KeyCode::Left => {
                            let in_explorer = app.is_explorer();
                            if app.navigate_up()
                                && in_explorer
                                && !app.is_explorer()
                                && app.results.searching
                                && !app.input.is_empty()
                                && !app.is_pin_mode()
                            {
                                pending = true;
                                last_key = Instant::now();
                            }
                        }
                        KeyCode::Home => app.cursor = 0,
                        KeyCode::End => app.cursor = app.input.len(),
                        KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.cursor = 0
                        }
                        KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.cursor = app.input.len()
                        }

                        KeyCode::Char(c)
                            if key.modifiers == KeyModifiers::NONE
                                || key.modifiers == KeyModifiers::SHIFT =>
                        {
                            app.insert_char(c);
                            pending = true;
                            last_key = Instant::now();
                        }
                        KeyCode::Char('f') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            if app.is_explorer() {
                                app.open_create_prompt(CreateKind::File);
                            }
                        }
                        KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            if app.is_explorer() {
                                app.open_create_prompt(CreateKind::Directory);
                            }
                        }
                        KeyCode::Char('x') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            if app.is_explorer() {
                                app.open_delete_confirm();
                            }
                        }
                        KeyCode::Char('t') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            let msg = toggle_pin(&mut app);
                            app.status = Some(msg);
                        }
                        KeyCode::Char('g') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                            app.local_enabled = !app.local_enabled;
                            app.selected = 0;
                            app.scroll_offset = 0;
                            app.status = Some(
                                if app.local_enabled {
                                    "scope: local + global"
                                } else {
                                    "scope: global only"
                                }
                                .to_string(),
                            );
                            pending = true;
                            last_key = Instant::now();
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    };

    tui_restore(&mut terminal);
    Ok(result)
}

fn handle_mouse(
    app: &mut App,
    mouse: MouseEvent,
    last_click: &mut Option<(Instant, u16, u16, usize)>,
) -> Option<PathBuf> {
    if app.is_create_prompt() || app.is_delete_confirm() {
        return None;
    }
    let in_side = app.has_side_pane() && app.layout.side_contains(mouse.column, mouse.row);
    let in_main = app
        .layout
        .row_at(mouse.column, mouse.row, app.scroll_offset)
        .is_some();
    match mouse.kind {
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
            if in_side {
                app.set_focus(PaneFocus::Side);
            } else if in_main {
                app.set_focus(PaneFocus::Main);
            }
            if matches!(mouse.kind, MouseEventKind::ScrollUp) {
                app.move_up();
            } else {
                app.move_down();
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if in_side {
                if let Some(idx) = app
                    .layout
                    .side_row_at(mouse.column, mouse.row, app.side_scroll)
                {
                    if idx < app.side_len() {
                        let now = Instant::now();
                        let double = last_click
                            .map(|(t, c, r, i)| {
                                t.elapsed() < Duration::from_millis(400)
                                    && c == mouse.column
                                    && r == mouse.row
                                    && i == idx
                            })
                            .unwrap_or(false);
                        app.set_focus(PaneFocus::Side);
                        app.side_selected = idx;
                        app.clamp_side_selected();
                        if double {
                            *last_click = None;
                            return resolve_selection(app);
                        }
                        *last_click = Some((now, mouse.column, mouse.row, idx));
                    }
                }
                return None;
            }
            if let Some(pos) =
                app.layout
                    .cursor_at_search_click(mouse.column, mouse.row, app.input.len())
            {
                app.set_focus(PaneFocus::Main);
                app.cursor = pos;
                return None;
            }
            if let Some(idx) = app
                .layout
                .row_at(mouse.column, mouse.row, app.scroll_offset)
            {
                if idx < app.visible_count() {
                    let now = Instant::now();
                    let double = last_click
                        .map(|(t, c, r, i)| {
                            t.elapsed() < Duration::from_millis(400)
                                && c == mouse.column
                                && r == mouse.row
                                && i == idx
                        })
                        .unwrap_or(false);
                    app.set_focus(PaneFocus::Main);
                    app.selected = idx;
                    app.clamp_selected();
                    if double {
                        *last_click = None;
                        return resolve_selection(app);
                    }
                    *last_click = Some((now, mouse.column, mouse.row, idx));
                }
            }
        }
        _ => {}
    }
    None
}
