use codemap::app::{App, View};
use codemap::custom::Scope as CustomScope;
use codemap::keys::{self, Action};
use codemap::ui;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

pub const KEYS_W: u16 = 100;
pub const KEYS_H: u16 = 30;

thread_local! {
    static KEYS_SIZE: std::cell::Cell<(u16, u16)> = const { std::cell::Cell::new((KEYS_W, KEYS_H)) };
}

pub fn keys_size() -> (u16, u16) {
    KEYS_SIZE.with(std::cell::Cell::get)
}

pub fn with_keys_size<T>(size: (u16, u16), walk: impl FnOnce() -> T) -> T {
    let before = KEYS_SIZE.with(|kept| kept.replace(size));
    let walked = walk();
    KEYS_SIZE.with(|kept| kept.set(before));
    walked
}

const STEPS_OF_A_WALK: usize = 800;
const STEPS_BEFORE_STARTING_AGAIN: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WhereKeysGo {
    view: View,
    page: View,
    pane: ui::help::Pane,
    file_history: bool,
    commit_open: bool,
    message: bool,
    blame_diff: bool,
    help: bool,
    asking: bool,
    committing: bool,
    typing: bool,
    closing: bool,
}

pub fn where_keys_go(app: &App) -> WhereKeysGo {
    WhereKeysGo {
        view: app.view,
        page: app.page(),
        pane: ui::help::pane(app),
        file_history: app.file_history.is_some(),
        commit_open: app.commit_is_open(),
        message: app.message_chosen(),
        blame_diff: app.blame.as_ref().is_some_and(|page| page.diff.is_some()),
        help: app.show_help,
        asking: app.confirm.is_some(),
        committing: app.commit.open,
        typing: app.input.is_some(),
        closing: app.outcome.is_some(),
    }
}

impl WhereKeysGo {
    fn next_door_to(&self, other: &WhereKeysGo) -> bool {
        let row_apart = WhereKeysGo {
            message: other.message,
            ..*self
        };
        self != other && row_apart == *other
    }
}

fn drawn(app: &mut App) -> Buffer {
    codemap::util::freeze_time(super::the_clock());
    let (w, h) = keys_size();
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    ui::render_buf(&mut buf, area, app);
    buf
}

pub fn rows_of(text: &str) -> String {
    let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
    rows.join("\n").trim_end().to_string()
}

pub fn screen_of(app: &mut App) -> String {
    rows_of(&ui::buffer_text(&drawn(app)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pressed {
    pub key: KeyEvent,
    pub acted: bool,
    pub stirs: bool,
    pub named_action: bool,
    pub lends_the_terminal: bool,
    pub closes: bool,
    pub leaves_a_message: bool,
    pub asks: bool,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Opened,
    Pressed(Pressed),
}

pub fn press_and_see(app: &mut App, key: KeyEvent) -> Pressed {
    app.message = None;
    let before = drawn(app);
    let action = keys::handle(app, key);
    let after = drawn(app);
    let named_action = !matches!(action, Action::None | Action::Redraw);
    let changed = before != after;
    Pressed {
        key,
        acted: named_action || changed,
        stirs: changed && !named_action,
        named_action,
        lends_the_terminal: matches!(action, Action::Edit(_)),
        closes: app.outcome.is_some(),
        leaves_a_message: named_action || app.message.is_some(),
        asks: app.confirm.is_some(),
        before: rows_of(&ui::buffer_text(&before)),
        after: rows_of(&ui::buffer_text(&after)),
    }
}

struct Walk(u64);

impl Walk {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % below as u64) as usize
    }
}

fn tab_or_scope_shown(app: &App) -> Option<KeyEvent> {
    let at = match app.view {
        View::Custom => CustomScope::ALL.iter().position(|s| *s == app.custom.scope),
        view => view.tabs().iter().position(|v| *v == view),
    }?;
    let digit = char::from_digit(at as u32 + 1, 10)?;
    Some(KeyEvent::new(KeyCode::Char(digit), KeyModifiers::NONE))
}

fn in_a_fixed_order(mut keys: Vec<KeyEvent>) -> Vec<KeyEvent> {
    keys.sort_by_key(|key| format!("{key:?}"));
    keys
}

pub fn named(keys: &[KeyEvent]) -> Vec<String> {
    keys.iter()
        .map(|k| match k.modifiers.difference(KeyModifiers::SHIFT) {
            KeyModifiers::NONE => format!("{:?}", k.code),
            KeyModifiers::CONTROL => format!("ctrl {:?}", k.code),
            held => format!("{held:?} {:?}", k.code),
        })
        .collect()
}

struct Presses<'a> {
    open: &'a dyn Fn() -> App,
    app: App,
    start: WhereKeysGo,
    pending: Vec<KeyEvent>,
    doors: Vec<KeyEvent>,
    steps: Vec<Step>,
}

impl Presses<'_> {
    fn press(&mut self, key: KeyEvent) -> (Pressed, bool) {
        let pressed = press_and_see(&mut self.app, key);
        self.steps.push(Step::Pressed(pressed.clone()));
        if pressed.acted {
            self.pending.retain(|k| *k != key);
        }
        let now = where_keys_go(&self.app);
        if self.start.next_door_to(&now) && !self.doors.contains(&key) {
            self.doors.push(key);
        }
        let moved = now != self.start;
        if moved {
            self.come_back();
        }
        (pressed, moved)
    }

    fn press_from_next_door(&mut self, key: KeyEvent) {
        for door in self.doors.clone() {
            let went = press_and_see(&mut self.app, door);
            self.steps.push(Step::Pressed(went));
            if !self.start.next_door_to(&where_keys_go(&self.app)) {
                self.come_back();
                continue;
            }
            let pressed = press_and_see(&mut self.app, key);
            self.steps.push(Step::Pressed(pressed.clone()));
            let home = where_keys_go(&self.app) == self.start;
            if !home {
                self.come_back();
            }
            if pressed.acted && home {
                self.pending.retain(|k| *k != key);
                return;
            }
        }
    }

    fn come_back(&mut self) {
        if self.app.outcome.is_none() {
            let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
            let back = press_and_see(&mut self.app, esc);
            let acted = back.acted;
            self.steps.push(Step::Pressed(back));
            if acted {
                self.pending.retain(|k| *k != esc);
            }
            if where_keys_go(&self.app) == self.start {
                return;
            }
        }
        self.open_again();
    }

    fn press_after_stirring(&mut self, key: KeyEvent, stirring: &[KeyEvent]) -> bool {
        for stir in stirring.iter().chain(stirring) {
            let (stirred, moved) = self.press(*stir);
            if !stirred.acted || moved {
                continue;
            }
            let (pressed, moved) = self.press(key);
            if pressed.acted {
                return pressed.stirs && !moved;
            }
        }
        false
    }

    fn try_what_is_left_here(&mut self) {
        for key in self.pending.clone() {
            self.press(key);
        }
    }

    fn open_again(&mut self) {
        self.app = (self.open)();
        self.steps.push(Step::Opened);
    }
}

pub fn every_listed_key_does_something(name: &str, open: &dyn Fn() -> App) -> Vec<Step> {
    every_key_does_something_when_listed(name, open, &|as_the_box_lists_them| as_the_box_lists_them)
}

pub fn every_key_does_something_when_listed(
    name: &str,
    open: &dyn Fn() -> App,
    listed: &dyn Fn(Vec<KeyEvent>) -> Vec<KeyEvent>,
) -> Vec<Step> {
    let app = open();
    let start = where_keys_go(&app);
    let shown = tab_or_scope_shown(&app);
    let in_the_box = ui::help::keys_here(&app)
        .into_iter()
        .filter(|k| Some(*k) != shown)
        .collect();
    let pending = in_a_fixed_order(listed(in_the_box));
    assert!(!pending.is_empty(), "{name}: the box lists no keys");
    let mut presses = Presses {
        open,
        app,
        start,
        pending: pending.clone(),
        doors: Vec::new(),
        steps: vec![Step::Opened],
    };
    let mut stirring = Vec::new();
    for key in pending {
        let (pressed, moved) = presses.press(key);
        if pressed.stirs && !moved {
            stirring.push(key);
        }
    }
    loop {
        let before = presses.pending.len();
        for key in presses.pending.clone() {
            if presses.press_after_stirring(key, &stirring) {
                stirring.push(key);
            }
        }
        if presses.pending.len() == before {
            break;
        }
    }
    for key in presses.pending.clone() {
        presses.press_from_next_door(key);
    }
    for key in presses.pending.clone() {
        presses.open_again();
        presses.press(key);
    }
    let mut pool = stirring;
    pool.extend(presses.pending.iter().copied());
    let mut walk = Walk(name.len() as u64);
    for step in 1..=STEPS_OF_A_WALK {
        if presses.pending.is_empty() || pool.is_empty() {
            break;
        }
        let key = pool[walk.next(pool.len())];
        let (pressed, moved) = presses.press(key);
        if moved {
            pool.retain(|k| *k != key || presses.pending.contains(k));
            continue;
        }
        if pressed.acted {
            presses.try_what_is_left_here();
        }
        if step % STEPS_BEFORE_STARTING_AGAIN == 0 {
            presses.open_again();
        }
    }
    assert!(
        presses.pending.is_empty(),
        "{name}: the box lists {:?}, which did nothing",
        named(&presses.pending)
    );
    presses.steps
}

pub fn every_key() -> Vec<KeyEvent> {
    let plain = |code| KeyEvent::new(code, KeyModifiers::NONE);
    let held = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let mut every: Vec<KeyEvent> = (' '..='~')
        .map(|c| ui::help::named_key(&c.to_string()).unwrap_or(plain(KeyCode::Char(c))))
        .collect();
    every.extend(
        [
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Insert,
        ]
        .map(plain),
    );
    every.extend((1..=12).map(|n| plain(KeyCode::F(n))));
    every.extend(['d', 'u', 'c'].map(held));
    every
}

pub fn listed_held(key: &KeyEvent) -> bool {
    ui::help::held_keys()
        .iter()
        .any(|held| held.code == key.code && held.modifiers == key.modifiers)
}

pub fn held_with_alt_or_ctrl(keys: &[KeyEvent]) -> Vec<KeyEvent> {
    let mut held: Vec<KeyEvent> = Vec::new();
    for key in keys.iter().filter(|k| !ui::help::is_held(k)) {
        for with in [KeyModifiers::ALT, KeyModifiers::CONTROL] {
            let pressed = KeyEvent::new(key.code, key.modifiers | with);
            if !listed_held(&pressed) && !held.contains(&pressed) {
                held.push(pressed);
            }
        }
    }
    held
}

pub fn shifted_keys_of_their_own() -> Vec<KeyEvent> {
    [
        KeyCode::Enter,
        KeyCode::Esc,
        KeyCode::Backspace,
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::PageUp,
        KeyCode::PageDown,
    ]
    .map(|code| KeyEvent::new(code, KeyModifiers::SHIFT))
    .to_vec()
}

fn as_listed(pressed: KeyEvent) -> KeyEvent {
    let code = match pressed.code {
        KeyCode::BackTab => KeyCode::Tab,
        KeyCode::Delete => KeyCode::Backspace,
        code => code,
    };
    KeyEvent::new(code, pressed.modifiers - KeyModifiers::SHIFT)
}

fn listed_as(listed: &[KeyEvent], pressed: KeyEvent) -> bool {
    listed.iter().any(|k| as_listed(*k) == as_listed(pressed))
}

pub fn keys_the_box_does_not_list_do_nothing(name: &str, open: &dyn Fn() -> App) {
    let mut app = open();
    assert!(
        app.confirm.is_none(),
        "{name}: every other key answers a question, so unlisted keys are tried with none open"
    );
    let listed = ui::help::keys_here(&app);
    let mut acted = Vec::new();
    for pressed in every_key() {
        if listed_as(&listed, pressed) {
            continue;
        }
        if press_and_see(&mut app, pressed).acted {
            acted.push(pressed);
            app = open();
        }
    }
    let mut plain = every_key();
    plain.extend(listed.iter().copied());
    for pressed in held_with_alt_or_ctrl(&plain)
        .into_iter()
        .chain(shifted_keys_of_their_own())
    {
        if press_and_see(&mut app, pressed).acted {
            acted.push(pressed);
            app = open();
        }
    }
    assert!(
        acted.is_empty(),
        "{name}: keys the box does not list did something: {:?}",
        named(&acted)
    );
}

pub fn the_box_is_exact(name: &str, open: &dyn Fn() -> App) {
    every_listed_key_does_something(name, open);
    keys_the_box_does_not_list_do_nothing(name, open);
}
