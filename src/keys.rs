use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::{App, Focus, Input, InputKind, Location, Outcome, View};
use crate::commit::{self, Field};
use crate::custom::Scope;
use crate::open::{Browser, Opener};
use crate::reading::Reading;
use crate::sideways::Moved;
use crate::ui::diff::{Heights, Rows};
use crate::util;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Redraw,
    Quit,
    Edit(Location),
    Open(Opener, Location),
    OwnApp(PathBuf),
    Copy(String),
    Browse(String),
    Pin(&'static str),
}

const HELD: KeyModifiers = KeyModifiers::CONTROL
    .union(KeyModifiers::ALT)
    .union(KeyModifiers::SUPER)
    .union(KeyModifiers::HYPER)
    .union(KeyModifiers::META);

fn let_through(key: KeyEvent) -> Option<KeyEvent> {
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    if key.modifiers.intersects(HELD) {
        let listed = crate::ui::help::held_keys()
            .iter()
            .any(|held| held.code == key.code && held.modifiers == key.modifiers);
        return listed.then_some(key);
    }
    match key.code {
        KeyCode::Char(c) if shift => Some(KeyEvent {
            code: KeyCode::Char(c.to_ascii_uppercase()),
            ..key
        }),
        KeyCode::Char(_) | KeyCode::BackTab => Some(key),
        _ if shift => None,
        _ => Some(key),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Page(View),
    FileHistory(String),
    Blame(String),
    Commit(String),
}

const MOST_HELD_MOVES: usize = 1000;

#[derive(Debug, Default)]
pub struct HeldMoves {
    at: Option<Place>,
    keys: Vec<KeyEvent>,
}

impl HeldMoves {
    fn hold(&mut self, at: Place, key: KeyEvent) {
        self.forget_unless_at(&at);
        if moved_by(key).is_some_and(|rows| rows == i64::MIN || rows == i64::MAX) {
            self.keys.clear();
        }
        if self.keys.len() < MOST_HELD_MOVES {
            self.keys.push(key);
        }
        self.at = Some(at);
    }

    fn forget_unless_at(&mut self, place: &Place) {
        if self.at.as_ref().is_some_and(|at| at != place) {
            *self = HeldMoves::default();
        }
    }

    fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

fn place(app: &App) -> Place {
    if let Some(blame) = &app.blame {
        return Place::Blame(blame.path.clone());
    }
    if let Some(file) = &app.file_history {
        return Place::FileHistory(file.path.clone());
    }
    match app.selected_commit() {
        Some(commit) if app.commit_is_open() => Place::Commit(commit.sha.clone()),
        _ => Place::Page(app.page()),
    }
}

fn still_reading(app: &App) -> bool {
    let unknown = !app.repo_known;
    match app.page() {
        View::Files => !app.files.loaded,
        View::Custom => !app.custom.loaded,
        View::Status => unknown || !app.status.loaded,
        View::Changes => unknown || !app.diffs_loaded,
        View::History if app.commit_is_open() => {
            app.history.focus == Focus::Rail && app.open_commit_files().is_none()
        }
        View::History => !app.shown_history_loaded(),
        View::Branches => unknown || !app.branches.loaded,
        View::Worktrees => !app.worktrees.loaded,
        View::Blame => app.blame.as_ref().is_some_and(|page| page.read.is_none()),
    }
}

pub fn caught_up(app: &mut App) -> bool {
    if app.held.is_empty() {
        return false;
    }
    app.held.forget_unless_at(&place(app));
    if app.held.is_empty() || still_reading(app) {
        return false;
    }
    let held = std::mem::take(&mut app.held);
    for key in held.keys {
        page_key(app, app.page(), key);
    }
    true
}

pub fn handle(app: &mut App, key: KeyEvent) -> Action {
    app.keys_typed_after_the_read();
    handled(app, key)
}

pub const NOT_TAKEN_WHILE_IT_READ: &str = "typed before the page was read again · nothing done";

pub fn handle_typed_during_a_read(app: &mut App, key: KeyEvent) -> Action {
    let Some(key) = let_through(key).filter(|key| key.kind != KeyEventKind::Release) else {
        return Action::None;
    };
    if !taken_while_a_page_reads(key) {
        return not_taken_while_it_read(app, key);
    }
    let said_by_the_read = app.message.take();
    let done = handled(app, key);
    if app.message.is_none() {
        app.message = said_by_the_read;
    }
    done
}

fn taken_while_a_page_reads(key: KeyEvent) -> bool {
    moved_by(as_on_a_page(key)).is_some() || crate::ui::help::helps_or_leaves(&key)
}

fn not_taken_while_it_read(app: &mut App, key: KeyEvent) -> Action {
    let said_already = app
        .message
        .as_deref()
        .is_some_and(|said| said.ends_with(NOT_TAKEN_WHILE_IT_READ));
    if said_already || asks_to_read_again(app, key) {
        return Action::None;
    }
    let Some(name) = crate::ui::help::name_here(app, &key) else {
        return Action::None;
    };
    app.message = Some(format!("{name} {NOT_TAKEN_WHILE_IT_READ}"));
    Action::Redraw
}

fn asks_to_read_again(app: &App, key: KeyEvent) -> bool {
    key.code == KeyCode::Char('r')
        && !key.modifiers.contains(KeyModifiers::CONTROL)
        && app.reads_again_here()
}

pub fn says_yes(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('y') && key.modifiers.is_empty() && key.kind == KeyEventKind::Press
}

fn handled(app: &mut App, key: KeyEvent) -> Action {
    let done = handle_now(app, key);
    app.held.forget_unless_at(&place(app));
    done
}

fn handle_now(app: &mut App, key: KeyEvent) -> Action {
    if key.kind == KeyEventKind::Release {
        return Action::None;
    }
    let key = match let_through(key) {
        Some(key) => key,
        None if app.confirm.is_some() => key,
        None => return Action::None,
    };
    let had_message = app.message.take().is_some();
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        app.outcome = Some(Outcome::Quit);
        return Action::Quit;
    }
    if app.confirm.is_some() {
        return confirm_key(app, key);
    }
    if app.commit.open {
        return commit_key(app, key);
    }
    if app.input.is_some() {
        return input_key(app, key);
    }
    if app.show_help {
        return help_key(app, key);
    }
    let key = as_on_a_page(key);
    if moved_by(key).is_some() && still_reading(app) {
        app.held.hold(place(app), key);
        return Action::Redraw;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let page = app.page();
    match key.code {
        KeyCode::Char('q') if !ctrl => return quit(app),
        KeyCode::Esc => {
            if page == View::Blame {
                app.leave_blame();
                return Action::Redraw;
            }
            if app.hide_details() || back_to_the_list_when_narrow(app) || out_of_the_details(app) {
                return Action::Redraw;
            }
            if page == View::History && app.shown_history().show_diff {
                app.shown_history_mut().show_diff = false;
                return Action::Redraw;
            }
            if app.file_history.is_some() {
                app.leave_file_history();
                return Action::Redraw;
            }
            if app.view == View::Changes && app.changes.anchor.is_some() {
                app.changes.anchor = None;
                return Action::Redraw;
            }
            if app.view == View::Files && app.files.focus == Focus::Body {
                app.files.focus = Focus::Rail;
                return Action::Redraw;
            }
            if app.view == View::Status && app.status.focus == Focus::Body {
                app.status.focus = Focus::Rail;
                return Action::Redraw;
            }
            if page == View::Custom && app.custom.inside {
                app.custom.step_out();
                return Action::Redraw;
            }
            return quit(app);
        }
        KeyCode::Char('?') => {
            app.show_help = true;
            app.help_scroll = 0;
            return Action::Redraw;
        }
        KeyCode::Char(c @ '1'..='9') if app.view == View::Custom => {
            let Some(&scope) = Scope::ALL.get(c as usize - '1' as usize) else {
                return Action::None;
            };
            app.file_history = None;
            app.blame = None;
            app.custom.set_scope(scope);
            return Action::Redraw;
        }
        KeyCode::Char(c @ '1'..='9') if app.view.tabs().len() > 1 => {
            let Some(&view) = app.view.tabs().get(c as usize - '1' as usize) else {
                return Action::None;
            };
            app.file_history = None;
            app.blame = None;
            app.view = view;
            if view == View::History
                && app.history.detail.is_none()
                && !app.history.commits.is_empty()
            {
                app.history_move(0);
            }
            app.branches_shown();
            app.worktrees_entered();
            app.drain_if_sync();
            return Action::Redraw;
        }
        KeyCode::Char('B') if page == View::Blame => return blame_commit_page(app),
        KeyCode::Char('y') if !ctrl && page == View::Blame => return copy_blamed_sha(app),
        KeyCode::Char('L') if page == View::Blame => {
            app.blame_to_history();
            return Action::Redraw;
        }
        KeyCode::Char('A') if blame_opens_here(app, page) => {
            app.open_blame();
            return Action::Redraw;
        }
        KeyCode::Char('B') if app.view == View::Branches => return branch_page(app),
        KeyCode::Char('B') if page == View::History => return commit_page(app),
        KeyCode::Char('y') if !ctrl && page == View::History => {
            return match app.selected_commit() {
                Some(commit) => Action::Copy(commit.sha.clone()),
                None => Action::None,
            };
        }
        KeyCode::Char('L')
            if matches!(
                page,
                View::Files | View::Custom | View::Status | View::Changes
            ) || (page == View::History && app.commit_is_open()) =>
        {
            app.open_file_history();
            return Action::Redraw;
        }
        KeyCode::Char('y') if !ctrl && app.view == View::Branches => {
            return match app.branches.selected() {
                Some(branch) => Action::Copy(branch.name.clone()),
                None => Action::None,
            };
        }
        _ if asks_to_read_again(app, key) => {
            let read = !still_reading(app) && app.read_again();
            return match read || had_message {
                true => Action::Redraw,
                false => Action::None,
            };
        }
        KeyCode::Char('y') if !ctrl && app.view == View::Worktrees => {
            return match app.worktrees.selected() {
                Some(entry) => Action::Copy(entry.checkout.path.display().to_string()),
                None => Action::None,
            };
        }
        KeyCode::Char('e') if !ctrl => return edit(app),
        KeyCode::Char('o') if !ctrl => return own_app(app),
        KeyCode::Char('E') => return open(app, Opener::VsCode),
        KeyCode::Char('b') if !ctrl && app.view != View::Worktrees => return browse(app),
        KeyCode::Char('B') if app.view != View::Worktrees => return open(app, Opener::GitHub),
        KeyCode::Char('y') if !ctrl => {
            return match app.location() {
                Some(Location {
                    path,
                    line: Some(line),
                    ..
                }) => Action::Copy(format!("{path}:{line}")),
                Some(Location { path, .. }) => Action::Copy(path),
                None => Action::None,
            };
        }
        KeyCode::Char('/') if page == View::Files => {
            app.start_filter();
            app.input = Some(Input {
                kind: InputKind::Filter,
                text: String::new(),
            });
            return Action::Redraw;
        }
        KeyCode::Char('/') if page == View::Custom => {
            app.custom.start_find();
            app.input = Some(Input {
                kind: InputKind::FindEntry,
                text: String::new(),
            });
            return Action::Redraw;
        }
        KeyCode::Char('/') if in_the_commit_list(app, page) => {
            app.start_find();
            return Action::Redraw;
        }
        KeyCode::Char('a') if !ctrl && in_the_commit_list(app, page) => {
            app.toggle_reach();
            return Action::Redraw;
        }
        KeyCode::Char('p') if !ctrl => return Action::Pin("split"),
        KeyCode::Char('T') => return Action::Pin("tab"),
        KeyCode::Char('s') if !ctrl && matches!(page, View::Files | View::Changes) => {
            app.cycle_scope();
            return Action::Redraw;
        }
        KeyCode::Char('a') if !ctrl && matches!(page, View::Files | View::Changes) => {
            app.next_agent();
            return Action::Redraw;
        }
        KeyCode::Tab | KeyCode::BackTab => {
            return match toggle_focus(app) {
                true => Action::Redraw,
                false => Action::None,
            };
        }
        _ => {}
    }
    let r = page_key(app, page, key);
    if r == Action::None && had_message {
        Action::Redraw
    } else {
        r
    }
}

fn page_key(app: &mut App, page: View, key: KeyEvent) -> Action {
    match page {
        View::Files => files_key(app, key),
        View::Custom => custom_key(app, key),
        View::Status => status_key(app, key),
        View::Changes => changes_key(app, key),
        View::History => history_key(app, key),
        View::Branches => branches_key(app, key),
        View::Worktrees => worktrees_key(app, key),
        View::Blame => blame_key(app, key),
    }
}

pub fn paste(app: &mut App, text: &str) -> Action {
    if app.confirm.is_some() {
        app.answer(false);
        return Action::Redraw;
    }
    if app.commit.open && !app.commit.busy {
        app.commit.paste(text);
        return Action::Redraw;
    }
    let Some(input) = app.input.as_mut() else {
        return Action::None;
    };
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    input
        .text
        .extend(lines.join(" ").chars().filter_map(util::as_pasted));
    let typed = input.text.clone();
    match input.kind {
        InputKind::Filter => app.update_filter(&typed),
        InputKind::FindCommit => app.update_find(&typed),
        InputKind::FindEntry => app.custom.update_find(&typed),
        InputKind::Comment { .. } | InputKind::BranchName => {}
    }
    Action::Redraw
}

fn confirm_key(app: &mut App, key: KeyEvent) -> Action {
    match app.answer(says_yes(&key)) {
        Some(path) => Action::OwnApp(path),
        None => Action::Redraw,
    }
}

fn commit_key(app: &mut App, key: KeyEvent) -> Action {
    if app.commit.busy {
        return Action::None;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    match key.code {
        KeyCode::Esc => app.commit.close(),
        KeyCode::Enter if app.commit.field == Field::Subject => app.submit_commit(),
        KeyCode::Enter => app.commit.new_line(),
        KeyCode::Tab | KeyCode::BackTab => app.commit.other_field(),
        KeyCode::Backspace => app.commit.backspace(),
        KeyCode::Delete => app.commit.delete(),
        KeyCode::Left => app.commit.left(),
        KeyCode::Right => app.commit.right(),
        KeyCode::Home => app.commit.home(),
        KeyCode::End => app.commit.end(),
        KeyCode::Up => app.commit.up(),
        KeyCode::Down => app.commit.down(),
        KeyCode::PageUp => app.commit.page_up(),
        KeyCode::PageDown => app.commit.page_down(),
        KeyCode::Char('u') if ctrl => app.commit.clear_field(),
        KeyCode::Char(c) if !ctrl && !alt => app.commit.type_char(c),
        _ => return Action::None,
    }
    Action::Redraw
}

fn quit(app: &mut App) -> Action {
    app.outcome = Some(Outcome::Quit);
    Action::Quit
}

fn refused(app: &mut App, at: &Location, verb: &str) -> bool {
    let why = crate::files::refusal(&app.root.join(&at.path), verb);
    let refused = why.is_some();
    if refused {
        app.message = why;
    }
    refused
}

fn edit(app: &mut App) -> Action {
    match app.location() {
        Some(at) if refused(app, &at, "edit") => Action::Redraw,
        Some(at) => Action::Edit(at),
        None => nothing_to_open(app),
    }
}

fn open(app: &mut App, opener: Opener) -> Action {
    match app.location() {
        Some(at) if opener != Opener::GitHub && refused(app, &at, "open") => Action::Redraw,
        Some(at) => Action::Open(opener, at),
        None => nothing_to_open(app),
    }
}

fn nothing_to_open(app: &mut App) -> Action {
    let why = match app.message_chosen() {
        true => Some("no file is selected".to_string()),
        false => app.missing_worktree(),
    };
    match why {
        Some(why) => {
            app.message = Some(why);
            Action::Redraw
        }
        None => Action::None,
    }
}

fn as_on_a_page(key: KeyEvent) -> KeyEvent {
    match key.code {
        KeyCode::Delete => KeyEvent {
            code: KeyCode::Backspace,
            ..key
        },
        _ => key,
    }
}

fn browse(app: &mut App) -> Action {
    match app.settings.browser {
        Browser::System => own_app(app),
        Browser::Apps(_) | Browser::Program(_) => open(app, Opener::Browser),
    }
}

fn own_app(app: &mut App) -> Action {
    if app.location().is_none() {
        return nothing_to_open(app);
    }
    match app.open_in_own_app() {
        Some(path) => Action::OwnApp(path),
        None => Action::Redraw,
    }
}

fn in_the_commit_list(app: &App, page: View) -> bool {
    page == View::History && app.file_history.is_none() && !app.history.show_diff
}

fn blame_opens_here(app: &App, page: View) -> bool {
    match page {
        View::Files | View::Custom | View::Status | View::Changes => true,
        View::History => app.file_history.is_some() || app.commit_is_open(),
        View::Branches | View::Worktrees | View::Blame => false,
    }
}

fn blame_commit_page(app: &mut App) -> Action {
    match app.blame_commit_link() {
        Ok(page) => Action::Browse(page),
        Err(why) => {
            app.message = Some(why);
            Action::Redraw
        }
    }
}

fn copy_blamed_sha(app: &mut App) -> Action {
    match app.blame_commit() {
        Ok(commit) => Action::Copy(commit.sha.clone()),
        Err(why) => {
            app.message = Some(why);
            Action::Redraw
        }
    }
}

fn blame_key(app: &mut App, key: KeyEvent) -> Action {
    if app.blame.as_ref().is_some_and(|page| page.diff.is_some()) {
        return blame_diff_key(app, key);
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let sideways = !app.blame_wraps && !ctrl;
    let Some(page) = app.blame.as_mut() else {
        return Action::None;
    };
    match key.code {
        KeyCode::Enter | KeyCode::Right => app.open_blame_diff(),
        KeyCode::Char('l') if sideways => page.sideways(Reading::right),
        KeyCode::Char('h') if sideways && page.columns() > 0 => page.sideways(Reading::left),
        KeyCode::Char('0') if sideways => page.sideways(Reading::first_column),
        KeyCode::Char('$') if sideways => page.sideways(Reading::last_column),
        KeyCode::Char('w') if !ctrl => app.toggle_blame_wrap(),
        _ => {
            let Some(rows) = moved_by(key) else {
                return Action::None;
            };
            page.move_by(rows);
        }
    }
    Action::Redraw
}

fn blame_diff_key(app: &mut App, key: KeyEvent) -> Action {
    if let KeyCode::Backspace | KeyCode::Enter = key.code {
        close_blame_diff(app);
        return Action::Redraw;
    }
    match diff_sideways_key(app, key) {
        DiffKey::Done => return Action::Redraw,
        DiffKey::AtTheLeftEdge => {
            close_blame_diff(app);
            return Action::Redraw;
        }
        DiffKey::NotSideways => {}
    }
    let rows = match key.code {
        KeyCode::Char(' ') => 30,
        _ => match moved_by(key) {
            Some(rows) => rows,
            None => return Action::None,
        },
    };
    let Some(diff) = app.blame.as_mut().and_then(|page| page.diff.as_mut()) else {
        return Action::None;
    };
    if let Some(files) = diff.files.as_deref() {
        let mut heights = Heights::new(&app.paint, &app.sideways);
        diff.scroll = Rows::new(files, files.len() > 1).moved(diff.scroll, rows, &mut heights);
    }
    Action::Redraw
}

fn close_blame_diff(app: &mut App) {
    if let Some(page) = app.blame.as_mut() {
        page.diff = None;
    }
}

fn branch_page(app: &mut App) -> Action {
    match app.branch_link() {
        Ok(page) => Action::Browse(page),
        Err(why) => {
            app.message = Some(why);
            Action::Redraw
        }
    }
}

fn commit_page(app: &mut App) -> Action {
    match app.commit_link() {
        Ok(page) => Action::Browse(page),
        Err(why) => {
            app.message = Some(why);
            Action::Redraw
        }
    }
}

fn help_key(app: &mut App, key: KeyEvent) -> Action {
    match key.code {
        KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter => {
            app.show_help = false;
            app.help_scroll = 0;
        }
        _ => match moved_by(key) {
            Some(rows) => app.help_scroll = scrolled(app.help_scroll, rows),
            None => return Action::None,
        },
    }
    Action::Redraw
}

fn scrolled(top: usize, rows: i64) -> usize {
    let top = i64::try_from(top).unwrap_or(i64::MAX);
    usize::try_from(top.saturating_add(rows).max(0)).unwrap_or(usize::MAX)
}

fn back_to_the_list_when_narrow(app: &mut App) -> bool {
    if !app.narrow || !app.shows_a_list() {
        return false;
    }
    let focus = match app.page() {
        View::Changes => &mut app.changes.focus,
        View::History if app.commit_is_open() => &mut app.history.focus,
        _ => return false,
    };
    std::mem::replace(focus, Focus::Rail) == Focus::Body
}

fn toggle_focus(app: &mut App) -> bool {
    if app.page() == View::Custom {
        let had_something_to_read = app.custom.selected().is_some();
        if let Some(said) = app.custom.tab(app.narrow) {
            app.message = Some(said);
        }
        return had_something_to_read;
    }
    if app.narrow && app.page() == View::History && app.file_history.is_some() {
        match app.shown_history().show_diff {
            true => app.shown_history_mut().show_diff = false,
            false => app.history_open(),
        }
        return true;
    }
    if app.narrow {
        if let Some(shown) = app.details_flag() {
            *shown = !*shown;
            return true;
        }
    }
    let focus = match app.page() {
        View::Files => &mut app.files.focus,
        View::Status => &mut app.status.focus,
        View::Changes => &mut app.changes.focus,
        View::History if app.commit_is_open() => &mut app.history.focus,
        View::Branches | View::Worktrees => return into_or_out_of_the_details(app),
        View::Custom | View::History | View::Blame => return false,
    };
    *focus = match *focus {
        Focus::Body => Focus::Rail,
        Focus::Rail => Focus::Body,
    };
    true
}

fn into_or_out_of_the_details(app: &mut App) -> bool {
    let Some(pane) = app.details_pane() else {
        return false;
    };
    if pane.inside {
        pane.inside = false;
        return true;
    }
    pane.inside = pane.overflows;
    pane.inside
}

fn out_of_the_details(app: &mut App) -> bool {
    match app.details_pane() {
        Some(pane) if pane.inside => {
            pane.inside = false;
            true
        }
        _ => false,
    }
}

fn details_key(app: &mut App, key: KeyEvent) -> Option<Action> {
    if !app.in_the_details() {
        return None;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if matches!(key.code, KeyCode::Char('h') | KeyCode::Left) && !ctrl {
        let left = app.hide_details() || out_of_the_details(app);
        return left.then_some(Action::Redraw);
    }
    let rows = moved_by(key)?;
    let pane = app.details_pane().filter(|pane| pane.overflows)?;
    pane.scroll_by(rows);
    Some(Action::Redraw)
}

fn input_key(app: &mut App, key: KeyEvent) -> Action {
    let Some(input) = app.input.as_mut() else {
        return Action::None;
    };
    let kind = input.kind.clone();
    let filtering = kind == InputKind::Filter;
    let finding = kind == InputKind::FindCommit;
    let entry = input.kind == InputKind::FindEntry;
    match key.code {
        KeyCode::Esc => {
            app.input = None;
            if filtering {
                app.finish_filter(false);
            }
            if finding {
                app.finish_find(false);
            }
            if entry {
                app.custom.finish_find(false);
            }
        }
        KeyCode::Enter => match input.kind.clone() {
            InputKind::Filter => {
                app.input = None;
                app.finish_filter(true);
            }
            InputKind::FindCommit => {
                app.input = None;
                app.finish_find(true);
            }
            InputKind::FindEntry => {
                app.input = None;
                app.custom.finish_find(true);
            }
            InputKind::Comment {
                path,
                start,
                end,
                hunk,
            } => {
                let text = input.text.clone();
                app.input = None;
                app.add_comment(path, start, end, hunk, text);
            }
            InputKind::BranchName => {
                let name = input.text.clone();
                app.input = None;
                app.create_branch(&name);
            }
        },
        KeyCode::Up if filtering => app.files_move(-1),
        KeyCode::Down if filtering => app.files_move(1),
        KeyCode::Up if finding => app.find_move(-1),
        KeyCode::Down if finding => app.find_move(1),
        KeyCode::Up if entry => app.custom.move_by(-1),
        KeyCode::Down if entry => app.custom.move_by(1),
        KeyCode::Backspace | KeyCode::Delete => {
            let kept = commit::char_before(&input.text, input.text.len());
            input.text.truncate(kept);
            let text = input.text.clone();
            typed(app, &text, &kind);
        }
        KeyCode::Char(c) => {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                if c == 'u' {
                    input.text.clear();
                }
            } else {
                input.text.push(c);
            }
            let text = input.text.clone();
            typed(app, &text, &kind);
        }
        _ => return Action::None,
    }
    Action::Redraw
}

fn typed(app: &mut App, text: &str, kind: &InputKind) {
    match kind {
        InputKind::Filter => app.update_filter(text),
        InputKind::FindCommit => app.update_find(text),
        InputKind::FindEntry => app.custom.update_find(text),
        InputKind::Comment { .. } | InputKind::BranchName => {}
    }
}

fn custom_text_key(app: &mut App, key: KeyEvent) -> Action {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let sideways = !app.custom.wraps();
    let custom = &mut app.custom;
    match key.code {
        KeyCode::Char('d') if ctrl => custom.scroll_text(15),
        KeyCode::Char('u') if ctrl => custom.scroll_text(-15),
        KeyCode::Up | KeyCode::Char('k') => custom.scroll_text(-1),
        KeyCode::Down | KeyCode::Char('j') => custom.scroll_text(1),
        KeyCode::PageDown | KeyCode::Char(' ') => custom.scroll_text(30),
        KeyCode::PageUp => custom.scroll_text(-30),
        KeyCode::Char('g') | KeyCode::Home => custom.text_top(),
        KeyCode::Char('G') | KeyCode::End => custom.text_end(),
        KeyCode::Right | KeyCode::Char('l') if sideways => custom.sideways(Reading::right),
        KeyCode::Left | KeyCode::Char('h') if !custom.at_the_left_edge() => {
            custom.sideways(Reading::left)
        }
        KeyCode::Left | KeyCode::Char('h') | KeyCode::Backspace => custom.step_out(),
        KeyCode::Char('0') if sideways => custom.sideways(Reading::first_column),
        KeyCode::Char('$') if sideways => custom.sideways(Reading::last_column),
        KeyCode::Char('w') if !ctrl => app.message = Some(custom.toggle_wrap().to_string()),
        KeyCode::Enter => return edit(app),
        _ => return Action::None,
    }
    Action::Redraw
}

fn custom_key(app: &mut App, key: KeyEvent) -> Action {
    if app.custom.inside {
        return custom_text_key(app, key);
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char('d') if ctrl => app.custom.move_by(10),
        KeyCode::Char('u') if ctrl => app.custom.move_by(-10),
        KeyCode::Up | KeyCode::Char('k') => app.custom.move_by(-1),
        KeyCode::Down | KeyCode::Char('j') => app.custom.move_by(1),
        KeyCode::PageDown => app.custom.move_by(20),
        KeyCode::PageUp => app.custom.move_by(-20),
        KeyCode::Char('g') | KeyCode::Home => app.custom.move_by(-(i32::MAX / 2)),
        KeyCode::Char('G') | KeyCode::End => app.custom.move_by(i32::MAX / 2),
        KeyCode::Right | KeyCode::Char('l') => {
            let next = Scope::ALL
                .iter()
                .position(|s| *s == app.custom.scope)
                .unwrap_or(0)
                + 1;
            if let Some(&scope) = Scope::ALL.get(next) {
                app.custom.set_scope(scope);
            }
        }
        KeyCode::Left | KeyCode::Char('h') => {
            let at = Scope::ALL
                .iter()
                .position(|s| *s == app.custom.scope)
                .unwrap_or(0);
            if let Some(&scope) = at.checked_sub(1).and_then(|i| Scope::ALL.get(i)) {
                app.custom.set_scope(scope);
            }
        }
        KeyCode::Enter => return edit(app),
        _ => return Action::None,
    }
    Action::Redraw
}

fn preview_key(app: &mut App, key: KeyEvent) -> Action {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let sideways = !app.preview_wraps();
    match key.code {
        KeyCode::Char('d') if ctrl => app.preview_scroll_by(15),
        KeyCode::Char('u') if ctrl => app.preview_scroll_by(-15),
        KeyCode::Up | KeyCode::Char('k') => app.preview_scroll_by(-1),
        KeyCode::Down | KeyCode::Char('j') => app.preview_scroll_by(1),
        KeyCode::PageDown | KeyCode::Char(' ') => app.preview_scroll_by(30),
        KeyCode::PageUp => app.preview_scroll_by(-30),
        KeyCode::Char('g') | KeyCode::Home => app.preview_top(),
        KeyCode::Char('G') | KeyCode::End => app.preview_end(),
        KeyCode::Right | KeyCode::Char('l') if sideways => app.preview_right(),
        KeyCode::Left | KeyCode::Char('h') if sideways && app.files.columns > 0 => {
            app.preview_left()
        }
        KeyCode::Left | KeyCode::Char('h') | KeyCode::Backspace => app.files.focus = Focus::Rail,
        KeyCode::Char('0') if sideways => app.preview_first_column(),
        KeyCode::Char('$') if sideways => app.preview_last_column(),
        KeyCode::Char('w') if !ctrl => app.toggle_wrap(),
        KeyCode::Enter => return edit(app),
        _ => return Action::None,
    }
    Action::Redraw
}

fn files_key(app: &mut App, key: KeyEvent) -> Action {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if app.files.focus == Focus::Body {
        return preview_key(app, key);
    }
    match key.code {
        KeyCode::Char('d') if ctrl => app.files_move(15),
        KeyCode::Char('u') if ctrl => app.files_move(-15),
        KeyCode::Up | KeyCode::Char('k') => app.files_move(-1),
        KeyCode::Down | KeyCode::Char('j') => app.files_move(1),
        KeyCode::PageDown => app.files_move(30),
        KeyCode::PageUp => app.files_move(-30),
        KeyCode::Char('g') | KeyCode::Home => app.files_move(-(i32::MAX / 2)),
        KeyCode::Char('G') | KeyCode::End => app.files_move(i32::MAX / 2),
        KeyCode::Right | KeyCode::Char('l') => app.files_right(),
        KeyCode::Left | KeyCode::Char('h') => app.files_left(),
        KeyCode::Enter => {
            if app.selected_file_row().is_some_and(|r| !r.dir) {
                return edit(app);
            }
            app.files_toggle();
        }
        _ => return Action::None,
    }
    Action::Redraw
}

fn status_key(app: &mut App, key: KeyEvent) -> Action {
    let held = KeyModifiers::CONTROL | KeyModifiers::ALT;
    match key.code {
        _ if key.modifiers.intersects(held) => return status_move_key(app, key),
        KeyCode::Char(' ') => app.toggle_staged(),
        KeyCode::Char('c') => app.open_commit_box(),
        KeyCode::Char('x') => app.ask_discard(),
        _ => return status_move_key(app, key),
    }
    Action::Redraw
}

fn status_move_key(app: &mut App, key: KeyEvent) -> Action {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if app.status.focus == Focus::Body {
        match diff_sideways_key(app, key) {
            DiffKey::Done => return Action::Redraw,
            DiffKey::AtTheLeftEdge => {
                app.status.focus = Focus::Rail;
                return Action::Redraw;
            }
            DiffKey::NotSideways => {}
        }
        match key.code {
            KeyCode::Char(']') => app.status.next_hunk(1),
            KeyCode::Char('[') => app.status.next_hunk(-1),
            _ => match moved_by(key) {
                Some(i64::MIN) => app.status.to_the_start(),
                Some(i64::MAX) => app.status.to_the_end(),
                Some(rows) => app.status_scroll(rows),
                None => return Action::None,
            },
        }
        return Action::Redraw;
    }
    match key.code {
        KeyCode::Char('d') if ctrl => app.status.move_by(15),
        KeyCode::Char('u') if ctrl => app.status.move_by(-15),
        KeyCode::Up | KeyCode::Char('k') => app.status.move_by(-1),
        KeyCode::Down | KeyCode::Char('j') => app.status.move_by(1),
        KeyCode::PageDown => app.status.move_by(30),
        KeyCode::PageUp => app.status.move_by(-30),
        KeyCode::Char('g') | KeyCode::Home => app.status.move_by(-(i32::MAX / 2)),
        KeyCode::Char('G') | KeyCode::End => app.status.move_by(i32::MAX / 2),
        KeyCode::Right | KeyCode::Char('l') if app.status.selected().is_some() => {
            app.status.focus = Focus::Body
        }
        _ => return Action::None,
    }
    Action::Redraw
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffKey {
    Done,
    AtTheLeftEdge,
    NotSideways,
}

fn diff_sideways_key(app: &mut App, key: KeyEvent) -> DiffKey {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let wraps = app.sideways.wraps;
    match key.code {
        _ if ctrl => return DiffKey::NotSideways,
        KeyCode::Right | KeyCode::Char('l') if !wraps => app.sideways.right(),
        KeyCode::Left | KeyCode::Char('h') => {
            if app.sideways.left() == Moved::AtTheLeftEdge {
                return DiffKey::AtTheLeftEdge;
            }
        }
        KeyCode::Char('0') if !wraps => app.sideways.first_column(),
        KeyCode::Char('$') if !wraps => app.sideways.last_column(),
        KeyCode::Char('w') => app.toggle_diff_wrap(),
        _ => return DiffKey::NotSideways,
    }
    DiffKey::Done
}

fn the_listed_file_is_in_conflict(app: &App) -> bool {
    app.diffs
        .get(app.changes.file)
        .is_some_and(|f| app.status.conflict_of(&f.path).is_some())
}

fn changes_key(app: &mut App, key: KeyEvent) -> Action {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if app.changes.focus == Focus::Rail {
        match key.code {
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => app.changes.focus = Focus::Body,
            KeyCode::Char(' ') if the_listed_file_is_in_conflict(app) => app.toggle_reviewed(),
            _ => match moved_by(key) {
                Some(rows) => app.next_file(as_far_as(rows)),
                None => return Action::None,
            },
        }
        return Action::Redraw;
    }
    match diff_sideways_key(app, key) {
        DiffKey::Done => return Action::Redraw,
        DiffKey::AtTheLeftEdge => {
            app.changes.focus = Focus::Rail;
            return Action::Redraw;
        }
        DiffKey::NotSideways => {}
    }
    match key.code {
        KeyCode::Char('d') if ctrl => app.changes_move(15),
        KeyCode::Char('u') if ctrl => app.changes_move(-15),
        KeyCode::Up | KeyCode::Char('k') => app.changes_move(-1),
        KeyCode::Down | KeyCode::Char('j') => app.changes_move(1),
        KeyCode::PageDown => app.changes_move(30),
        KeyCode::PageUp => app.changes_move(-30),
        KeyCode::Char('g') | KeyCode::Home => app.changes_to_the_start(),
        KeyCode::Char('G') | KeyCode::End => app.changes_to_the_end(),
        KeyCode::Char(']') => app.next_hunk(1),
        KeyCode::Char('[') => app.next_hunk(-1),
        KeyCode::Char('}') => app.next_file(1),
        KeyCode::Char('{') => app.next_file(-1),
        KeyCode::Char(' ') => app.toggle_reviewed(),
        KeyCode::Char('v') => {
            app.changes.anchor = match app.changes.anchor {
                Some(_) => None,
                None => Some(app.changes.row),
            }
        }
        KeyCode::Char('c') => app.start_comment(),
        KeyCode::Char('x') => app.delete_comment_at_cursor(),
        KeyCode::Char('P') => {
            if let Err(e) = app.send_draft(false) {
                app.message = Some(e);
            }
            if app.outcome.is_some() {
                return Action::Quit;
            }
        }
        KeyCode::Char('S') => {
            if let Err(e) = app.send_draft(true) {
                app.message = Some(e);
            }
            if app.outcome.is_some() {
                return Action::Quit;
            }
        }
        _ => return Action::None,
    }
    Action::Redraw
}

fn commit_page_key(app: &mut App, key: KeyEvent) -> Action {
    if app.history.focus == Focus::Body && !app.message_chosen() {
        match diff_sideways_key(app, key) {
            DiffKey::Done => return Action::Redraw,
            DiffKey::AtTheLeftEdge => {
                app.history.show_diff = false;
                return Action::Redraw;
            }
            DiffKey::NotSideways => {}
        }
    }
    match key.code {
        KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => app.history.show_diff = false,
        KeyCode::Char(']') => app.commit_hunk(true),
        KeyCode::Char('[') => app.commit_hunk(false),
        KeyCode::Char(' ') => app.commit_diff_scroll(30),
        KeyCode::Enter | KeyCode::Right | KeyCode::Char('l')
            if app.history.focus == Focus::Rail =>
        {
            app.history.focus = Focus::Body
        }
        _ => {
            let Some(rows) = moved_by(key) else {
                return Action::None;
            };
            match app.history.focus {
                Focus::Rail => app.commit_file_move(rows),
                Focus::Body => app.commit_diff_scroll(rows),
            }
        }
    }
    Action::Redraw
}

fn as_far_as(rows: i64) -> i32 {
    let farthest = i64::from(i32::MAX / 2);
    rows.clamp(-farthest, farthest) as i32
}

fn moved_by(key: KeyEvent) -> Option<i64> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    Some(match key.code {
        KeyCode::Char('d') if ctrl => 15,
        KeyCode::Char('u') if ctrl => -15,
        KeyCode::Up | KeyCode::Char('k') if !ctrl => -1,
        KeyCode::Down | KeyCode::Char('j') if !ctrl => 1,
        KeyCode::PageDown => 30,
        KeyCode::PageUp => -30,
        KeyCode::Char('g') | KeyCode::Home if !ctrl => i64::MIN,
        KeyCode::Char('G') | KeyCode::End if !ctrl => i64::MAX,
        _ => return None,
    })
}

fn history_key(app: &mut App, key: KeyEvent) -> Action {
    if app.commit_is_open() {
        return commit_page_key(app, key);
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if app.shown_history().show_diff {
        match diff_sideways_key(app, key) {
            DiffKey::Done => return Action::Redraw,
            DiffKey::AtTheLeftEdge => {
                app.shown_history_mut().show_diff = false;
                return Action::Redraw;
            }
            DiffKey::NotSideways => {}
        }
    }
    if app.shown_history().show_diff {
        let rows = match key.code {
            KeyCode::Char(' ') => Some(30),
            _ => moved_by(key),
        };
        match (key.code, rows) {
            (KeyCode::Backspace | KeyCode::Left | KeyCode::Enter, _) => {
                app.shown_history_mut().show_diff = false
            }
            (_, Some(rows)) => app.shown_diff_scroll(rows),
            (_, None) => return Action::None,
        }
        return Action::Redraw;
    }
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => app.history_move(-1),
        KeyCode::Down | KeyCode::Char('j') => app.history_move(1),
        KeyCode::Char('d') if ctrl => app.history_move(15),
        KeyCode::Char('u') if ctrl => app.history_move(-15),
        KeyCode::PageDown => app.history_move(30),
        KeyCode::PageUp => app.history_move(-30),
        KeyCode::Char('g') | KeyCode::Home => app.history_move(-(i32::MAX / 2)),
        KeyCode::Char('G') | KeyCode::End => app.history_move(i32::MAX / 2),
        KeyCode::Enter | KeyCode::Right => app.history_open(),
        _ => return Action::None,
    }
    Action::Redraw
}

fn branches_key(app: &mut App, key: KeyEvent) -> Action {
    if let Some(done) = details_key(app, key) {
        return done;
    }
    let held = KeyModifiers::CONTROL | KeyModifiers::ALT;
    match key.code {
        _ if key.modifiers.intersects(held) => return branches_move_key(app, key),
        KeyCode::Enter => app.switch_selected(),
        KeyCode::Char('n') => app.start_new_branch(),
        KeyCode::Char('m') => app.ask_merge(),
        KeyCode::Char('D') => app.ask_delete(),
        _ => return branches_move_key(app, key),
    }
    Action::Redraw
}

fn branches_move_key(app: &mut App, key: KeyEvent) -> Action {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char('d') if ctrl => app.branches_move(15),
        KeyCode::Char('u') if ctrl => app.branches_move(-15),
        KeyCode::Up | KeyCode::Char('k') => app.branches_move(-1),
        KeyCode::Down | KeyCode::Char('j') => app.branches_move(1),
        KeyCode::PageDown => app.branches_move(30),
        KeyCode::PageUp => app.branches_move(-30),
        KeyCode::Char('g') | KeyCode::Home => app.branches_move(-(i32::MAX / 2)),
        KeyCode::Char('G') | KeyCode::End => app.branches_move(i32::MAX / 2),
        _ => return Action::None,
    }
    Action::Redraw
}

fn worktrees_key(app: &mut App, key: KeyEvent) -> Action {
    if let Some(done) = details_key(app, key) {
        return done;
    }
    let held = KeyModifiers::CONTROL | KeyModifiers::ALT;
    match key.code {
        _ if key.modifiers.intersects(held) => return worktrees_move_key(app, key),
        KeyCode::Enter => app.show_selected_worktree(),
        _ => return worktrees_move_key(app, key),
    }
    Action::Redraw
}

fn worktrees_move_key(app: &mut App, key: KeyEvent) -> Action {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char('d') if ctrl => app.worktrees_move(15),
        KeyCode::Char('u') if ctrl => app.worktrees_move(-15),
        KeyCode::Up | KeyCode::Char('k') => app.worktrees_move(-1),
        KeyCode::Down | KeyCode::Char('j') => app.worktrees_move(1),
        KeyCode::PageDown => app.worktrees_move(30),
        KeyCode::PageUp => app.worktrees_move(-30),
        KeyCode::Char('g') | KeyCode::Home => app.worktrees_move(-(i32::MAX / 2)),
        KeyCode::Char('G') | KeyCode::End => app.worktrees_move(i32::MAX / 2),
        _ => return Action::None,
    }
    Action::Redraw
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn a_key_held_with_alt_ctrl_or_super_passes_only_when_a_box_lists_it() {
        let ctrl = |c| pressed(KeyCode::Char(c), KeyModifiers::CONTROL);
        for listed in [ctrl('c'), ctrl('d'), ctrl('u')] {
            assert_eq!(let_through(listed), Some(listed));
        }
        for held in [KeyModifiers::ALT, KeyModifiers::SUPER, KeyModifiers::META] {
            for c in ['e', 'o', 'b', 'y', 'j', '?', '1', '/', ' ', 'd'] {
                assert_eq!(let_through(pressed(KeyCode::Char(c), held)), None, "{c}");
            }
            assert_eq!(let_through(pressed(KeyCode::Enter, held)), None);
        }
        for c in ['e', 'j', 'h', 'q', 'p'] {
            assert_eq!(let_through(ctrl(c)), None, "{c}");
        }
        let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
        assert_eq!(let_through(pressed(KeyCode::Char('E'), ctrl_shift)), None);
        assert_eq!(let_through(pressed(KeyCode::Char('d'), ctrl_shift)), None);
        let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
        assert_eq!(let_through(pressed(KeyCode::Char('d'), ctrl_alt)), None);
    }

    #[test]
    fn shift_makes_a_capital_letter_and_its_own_key_of_enter_and_the_arrows() {
        let shift = KeyModifiers::SHIFT;
        let capital = pressed(KeyCode::Char('E'), shift);
        assert_eq!(let_through(capital), Some(capital));
        let bare = pressed(KeyCode::Char('E'), KeyModifiers::NONE);
        assert_eq!(let_through(bare), Some(bare));
        let reported_small = let_through(pressed(KeyCode::Char('e'), shift));
        assert_eq!(reported_small.map(|k| k.code), Some(KeyCode::Char('E')));
        let question = pressed(KeyCode::Char('?'), shift);
        assert_eq!(let_through(question), Some(question));
        let back_tab = pressed(KeyCode::BackTab, shift);
        assert_eq!(let_through(back_tab), Some(back_tab));
        for code in [
            KeyCode::Enter,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Esc,
            KeyCode::Backspace,
        ] {
            assert_eq!(let_through(pressed(code, shift)), None, "{code:?}");
            let plain = pressed(code, KeyModifiers::NONE);
            assert_eq!(let_through(plain), Some(plain), "{code:?}");
        }
    }
}
