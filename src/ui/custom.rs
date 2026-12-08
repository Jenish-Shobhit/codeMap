use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::{bold, code, parts, put, style, Areas, Line, Rail};
use crate::app::App;
use crate::custom::{CustomState, Item, Scope};
use crate::files::Seen;
use crate::reading::{Reading, Screen, Window};
use crate::theme::Theme;
use crate::util;

const FEWEST_RAIL: usize = 30;
const RAIL_SHARE: usize = 38;
const RAIL_MARGINS: usize = 2;
const INDENT: &str = "  ";
const GAP: usize = 2;
const MEASURE: usize = 96;
const DESC_LINES: usize = 6;
const HEAD_GAP: &str = "   ";
const FEWEST_NAME: usize = 12;
const FEWEST_DIGITS: usize = 4;
const NUMBER_GAP: &str = "  ";
const TEXT_TOP: u16 = 3;

pub fn rail_width(width: u16, custom: &CustomState) -> u16 {
    let most = usize::from(width) * RAIL_SHARE / 100;
    let wanted = custom.widest_row(INDENT.len(), GAP) + RAIL_MARGINS;
    let chosen = wanted.min(most).max(FEWEST_RAIL);
    u16::try_from(chosen).unwrap_or(width)
}

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    let t = app.theme;
    let body = a.body;
    if !app.custom.loaded {
        note(buf, body, &t, "reading customisations…");
        return;
    }
    app.custom.ensure_page();
    app.custom.scroll = rail(buf, a.rail, &app.custom, &t);
    if body.height == 0 || body.width == 0 {
        return;
    }
    let Some(item) = app.custom.selected().cloned() else {
        let finding = app.custom.find.is_some() && !app.custom.items().is_empty();
        let said = match finding {
            true => "no entry matches",
            false => nothing(app.custom.scope),
        };
        note(buf, body, &t, said);
        return;
    };
    match app.custom.inside {
        true => inside(buf, body, app, &item),
        false => detail(buf, body, app, &item),
    }
}

fn note(buf: &mut Buffer, body: Rect, t: &Theme, text: &str) {
    if body.height > 0 {
        put(
            buf,
            body.x,
            body.y,
            text,
            style(t.muted, t.body),
            body.width,
        );
    }
}

fn nothing(scope: Scope) -> &'static str {
    match scope {
        Scope::Project => "nothing is set up for Claude in this repository",
        Scope::Global => "nothing is set up for Claude in your home folder",
        Scope::Tools => "no tool configuration was found",
        Scope::Agents => "no other agent is set up here",
    }
}

fn rail(buf: &mut Buffer, area: Rect, custom: &CustomState, t: &Theme) -> usize {
    if area.width == 0 {
        return custom.scroll;
    }
    let width = usize::from(area.width).saturating_sub(RAIL_MARGINS);
    let selected = custom.selected_index();
    let finding = custom.find.is_some();
    let mut rows: Vec<(Line, bool)> = Vec::new();
    let mut first_of_group = 0;
    for group in custom.groups() {
        let shown: Vec<(usize, &Item)> = (first_of_group..)
            .zip(&group.items)
            .filter(|(_, item)| custom.shows(item))
            .collect();
        first_of_group += group.items.len();
        if finding && shown.is_empty() {
            continue;
        }
        rows.push((title_line(&group.title, shown.len(), width, t), false));
        for (at, item) in shown {
            let chosen = at == selected;
            rows.push((item_line(item, width, chosen, t), chosen));
        }
    }
    let height = usize::from(area.height);
    let chosen_row = rows.iter().position(|(_, chosen)| *chosen).unwrap_or(0);
    let mut scroll = custom.scroll.min(rows.len().saturating_sub(1));
    if chosen_row <= scroll {
        scroll = chosen_row.saturating_sub(1);
    } else if height > 0 && chosen_row >= scroll + height {
        scroll = chosen_row + 1 - height;
    }
    let mut r = Rail::new(buf, area, *t);
    for (line, _) in rows.into_iter().skip(scroll).take(height) {
        r.line(line);
    }
    scroll
}

fn title_line(title: &str, count: usize, width: usize, t: &Theme) -> Line<'static> {
    let (title_look, count_look) = match count {
        0 => (bold(style(t.muted, t.rail)), style(t.muted, t.rail)),
        _ => (bold(style(t.accent, t.rail)), bold(style(t.text, t.rail))),
    };
    let count = count.to_string();
    let title = util::truncate(title, width.saturating_sub(count.len() + 1));
    let pad = width.saturating_sub(util::width(&title) + count.len());
    Line::new()
        .push(title, title_look)
        .push(" ".repeat(pad), style(t.text, t.rail))
        .push(count, count_look)
}

fn item_line(item: &Item, width: usize, chosen: bool, t: &Theme) -> Line<'static> {
    let bg = match chosen {
        true => t.active_row,
        false => t.rail,
    };
    let name_look = match chosen {
        true => bold(style(t.text, bg)),
        false => style(t.text, bg),
    };
    let room = width.saturating_sub(INDENT.len());
    let (name, hint) = name_and_hint(&item.name, &item.hint, room);
    let pad = room.saturating_sub(util::width(&name) + util::width(&hint));
    let hint_look = match item.broken {
        true => style(t.modified, bg),
        false => style(t.muted, bg),
    };
    Line::new()
        .bg(bg)
        .push(INDENT, style(t.muted, bg))
        .push(name, name_look)
        .push(" ".repeat(pad), style(t.muted, bg))
        .push(hint, hint_look)
}

fn name_and_hint(name: &str, hint: &str, room: usize) -> (String, String) {
    let room_for_hint = room.checked_sub(util::width(name) + GAP);
    match room_for_hint.and_then(|left| hint_within(hint, left)) {
        Some(hint) => (name.to_string(), hint),
        None => (util::path_within(name, room), String::new()),
    }
}

const HINT_PARTS_BETWEEN: &str = " · ";
const MORE_WORDS: &str = "…";

fn hint_within(hint: &str, room: usize) -> Option<String> {
    hint_longest_first(hint)
        .into_iter()
        .find(|shorter| util::width(shorter) <= room)
}

const MORE_PARTS: &str = " · …";

fn fact_within(fact: &str, room: usize) -> String {
    let parts: Vec<&str> = fact.split(HINT_PARTS_BETWEEN).collect();
    let first = parts.first().copied().unwrap_or(fact);
    let fewer_parts = (1..parts.len())
        .rev()
        .map(|kept| format!("{}{MORE_PARTS}", parts[..kept].join(HINT_PARTS_BETWEEN)));
    let the_first_part_alone = (parts.len() > 1).then(|| format!("{first}{MORE_WORDS}"));
    let fewer_words = hint_longest_first(first).into_iter().skip(1);
    std::iter::once(fact.to_string())
        .chain(fewer_parts)
        .chain(the_first_part_alone)
        .chain(fewer_words)
        .find(|shorter| util::width(shorter) <= room)
        .unwrap_or_else(|| util::truncate(fact, room))
}

fn hint_longest_first(hint: &str) -> Vec<String> {
    let parts: Vec<&str> = hint.split(HINT_PARTS_BETWEEN).collect();
    let leading_parts = (1..parts.len())
        .rev()
        .map(|kept| parts[..kept].join(HINT_PARTS_BETWEEN));
    let words: Vec<&str> = match parts.len() {
        1 => hint.split(' ').collect(),
        _ => Vec::new(),
    };
    let leading_words = (1..words.len())
        .rev()
        .map(|kept| format!("{}{MORE_WORDS}", words[..kept].join(" ")));
    std::iter::once(hint.to_string())
        .chain(leading_parts)
        .chain(leading_words)
        .filter(|shorter| !shorter.trim().is_empty())
        .collect()
}

fn head(buf: &mut Buffer, body: Rect, t: &Theme, name: &str, rights: &[String]) {
    let width = usize::from(body.width);
    let gap = HEAD_GAP.len();
    let name_w = util::width(name);
    let fits = rights
        .iter()
        .find(|right| name_w + gap + util::width(right) <= width);
    let squeezed = || {
        rights
            .last()
            .filter(|right| util::width(right) + gap + FEWEST_NAME <= width)
    };
    let right = fits.or_else(squeezed);
    let right_w = right.map_or(0, |right| util::width(right));
    let name_room = match right {
        Some(_) => width - right_w - gap,
        None => width,
    };
    put(
        buf,
        body.x,
        body.y,
        &util::path_within(name, name_room),
        bold(style(t.text, t.body)),
        name_room as u16,
    );
    if let Some(right) = right {
        let x = body.x + (width - right_w) as u16;
        put(
            buf,
            x,
            body.y,
            right,
            style(t.muted, t.body),
            right_w as u16,
        );
    }
}

fn path_line(buf: &mut Buffer, body: Rect, t: &Theme, shown: &str) {
    if body.height < 2 {
        return;
    }
    let path = util::plain_line(shown);
    put(
        buf,
        body.x,
        body.y + 1,
        &util::path_within(&path, usize::from(body.width)),
        style(t.muted, t.body),
        body.width,
    );
}

fn description(desc: &str, width: usize) -> Vec<String> {
    let mut lines = parts::wrap(desc, width);
    if lines.len() > DESC_LINES {
        lines.truncate(DESC_LINES);
        if let Some(last) = lines.last_mut() {
            *last = util::truncate(&format!("{last}…"), width);
        }
    }
    lines
}

fn detail(buf: &mut Buffer, body: Rect, app: &mut App, item: &Item) {
    let t = app.theme;
    let width = usize::from(body.width);
    let bottom = body.y + body.height;
    head(buf, body, &t, &item.name, std::slice::from_ref(&item.kind));
    path_line(buf, body, &t, &app.tilde(&item.path));
    let mut y = body.y + TEXT_TOP;
    if let Some(desc) = &item.desc {
        for line in description(desc, width.min(MEASURE)) {
            if y >= bottom {
                return;
            }
            put(buf, body.x, y, &line, style(t.text, t.body), body.width);
            y += 1;
        }
        y += 1;
    }
    let key_w = item
        .facts
        .iter()
        .map(|(k, _)| util::width(k))
        .max()
        .unwrap_or(0);
    for (key, value) in &item.facts {
        if y >= bottom {
            return;
        }
        let room = width.saturating_sub(key_w + 2);
        Line::new()
            .push(util::pad(key, key_w + 2), style(t.muted, t.body))
            .push(fact_within(value, room), style(t.text, t.body))
            .draw(buf, body.x, y, body.width);
        y += 1;
    }
    let wraps = app.custom.wraps();
    let Some(page) = app.custom.page.as_mut() else {
        return;
    };
    let below = Rect::new(body.x, y + 1, body.width, bottom.saturating_sub(y + 1));
    match &mut page.read {
        Err(why) => note(buf, below, &t, &format!("cannot read it now: {why}")),
        Ok(reading) => the_head_of_the_text(buf, below, reading, wraps, &t),
    }
}

fn the_head_of_the_text(
    buf: &mut Buffer,
    area: Rect,
    reading: &mut Reading,
    wraps: bool,
    t: &Theme,
) {
    if reading.first >= reading.lines() || area.height < 2 {
        return;
    }
    put(
        buf,
        area.x,
        area.y,
        &"─".repeat(usize::from(area.width).min(MEASURE)),
        style(t.rule, t.body),
        area.width,
    );
    let rows = Rect::new(area.x, area.y + 1, area.width, area.height - 1);
    let digits = digits_for(reading.lines());
    let room = usize::from(rows.width).saturating_sub(digits + NUMBER_GAP.len());
    let screen = reading.screen(Window {
        top: reading.first,
        top_row: 0,
        height: usize::from(rows.height),
        from: 0,
        room,
        wraps,
    });
    draw_rows(buf, rows, &screen, digits, None, t);
}

fn inside(buf: &mut Buffer, body: Rect, app: &mut App, item: &Item) {
    let t = app.theme;
    let wraps = app.custom.wraps();
    let kind = item.kind.clone();
    path_line(buf, body, &t, &app.tilde(&item.path));
    let area = Rect::new(
        body.x,
        body.y + TEXT_TOP.min(body.height),
        body.width,
        body.height.saturating_sub(TEXT_TOP),
    );
    let reading = match app.custom.page.as_mut().map(|page| &mut page.read) {
        Some(Ok(reading)) => reading,
        Some(Err(why)) => {
            head(buf, body, &t, &item.name, &[kind]);
            note(buf, area, &t, &format!("cannot read it now: {why}"));
            return;
        }
        None => {
            head(buf, body, &t, &item.name, &[kind]);
            return;
        }
    };
    if reading.lines() == 0 {
        head(buf, body, &t, &item.name, &[kind]);
        note(buf, area, &t, "empty file");
        return;
    }
    let digits = digits_for(reading.lines());
    let room = usize::from(area.width).saturating_sub(digits + NUMBER_GAP.len());
    reading.fit(room, wraps);
    let screen = reading.screen(Window {
        top: reading.top,
        top_row: reading.row,
        height: usize::from(area.height),
        from: if wraps { 0 } else { reading.columns },
        room,
        wraps,
    });
    reading.seen = Seen {
        room,
        rows: usize::from(area.height),
        longest: screen.longest,
    };
    let place = place_in_the_file(reading, &screen, room, wraps);
    head(
        buf,
        body,
        &t,
        &item.name,
        &[format!("{place}{HEAD_GAP}{kind}"), place],
    );
    draw_rows(buf, area, &screen, digits, Some(reading.top), &t);
}

fn digits_for(lines: usize) -> usize {
    lines.to_string().len().max(FEWEST_DIGITS)
}

fn lines_shown(first: usize, last: usize, total: usize) -> String {
    match first == last {
        true => format!("line {first} of {total}"),
        false => format!("lines {first}–{last} of {total}"),
    }
}

fn place_in_the_file(reading: &Reading, screen: &Screen, room: usize, wraps: bool) -> String {
    let mut facts = Vec::new();
    if !wraps && reading.columns > 0 {
        let first = reading.columns + 1;
        facts.push(format!("columns {first}–{}", reading.columns + room));
    }
    let last = screen.last_line().unwrap_or(reading.top);
    facts.push(lines_shown(reading.top + 1, last + 1, reading.lines()));
    facts.join(" · ")
}

fn draw_rows(
    buf: &mut Buffer,
    area: Rect,
    screen: &Screen,
    digits: usize,
    cursor: Option<usize>,
    t: &Theme,
) {
    let gutter = digits + NUMBER_GAP.len();
    let room = usize::from(area.width).saturating_sub(gutter);
    for (y, shown) in (area.y..area.y + area.height).zip(&screen.rows) {
        let bg = match cursor == Some(shown.line) {
            true => t.active_row,
            false => t.body,
        };
        let number = match shown.first {
            true => format!("{:>digits$}", shown.line + 1),
            false => " ".repeat(digits),
        };
        Line::new()
            .bg(bg)
            .push(number, style(t.muted, bg))
            .push(NUMBER_GAP, style(t.text, bg))
            .draw(buf, area.x, y, area.width);
        if room == 0 {
            continue;
        }
        let x = area.x + gutter as u16;
        if shown.row.more_before {
            code::more_before(buf, x - 1, y, t, bg);
        }
        code::draw(buf, Rect::new(x, y, room as u16, 1), &shown.row, t, bg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_written_in_full_and_its_hint_gives_way_first() {
        let name = "security-findings-stay-private-until-released";
        assert_eq!(
            name_and_hint(name, "feedback", 60),
            (name.to_string(), "feedback".to_string())
        );
        assert_eq!(
            name_and_hint(name, "a much longer hint than fits", 60),
            (name.to_string(), "a much…".to_string())
        );
        assert_eq!(
            name_and_hint(name, "feedback", 50),
            (name.to_string(), String::new())
        );
        let (cut, hint) = name_and_hint(name, "feedback", 20);
        assert_eq!((util::width(&cut), hint.as_str()), (20, ""));
        assert_eq!(cut, "security-f…-released", "cut in its middle");
        assert_eq!(
            name_and_hint("CLAUDE.md", "", 7),
            ("CLA….md".to_string(), String::new())
        );
    }

    #[test]
    fn a_name_and_its_hint_never_take_more_than_the_room() {
        let names = ["", "x", "日本語の名前", "a-very-long-name-with-dashes"];
        let hints = ["", "Bash", "opus · 14 allowed · 2 denied", "説明の文"];
        for name in names {
            for hint in hints {
                for room in 0..50 {
                    let (n, h) = name_and_hint(name, hint, room);
                    let gap = if h.is_empty() { 0 } else { GAP };
                    let used = util::width(&n) + gap + util::width(&h);
                    assert!(used <= room, "{name:?} {hint:?} in {room}: {n:?} {h:?}");
                }
            }
        }
    }

    #[test]
    fn a_hint_is_written_whole_or_gives_way_a_whole_part_or_word_at_a_time() {
        let name = "explain-in-few-plain-words";
        let room = |hint_room: usize| util::width(name) + GAP + hint_room;
        assert_eq!(name_and_hint(name, "feedback", room(8)).1, "feedback");
        assert_eq!(name_and_hint(name, "feedback", room(7)).1, "");
        assert_eq!(
            name_and_hint(name, "feedback", room(7)).0,
            name,
            "the name stays whole when its hint gives way"
        );
        let settings = "fable · auto mode";
        assert_eq!(name_and_hint("settings.json", settings, 40).1, settings);
        assert_eq!(name_and_hint("settings.json", settings, 25).1, "fable");
        assert_eq!(name_and_hint("settings.json", settings, 19).1, "");
        let broken = "not read · too large";
        assert_eq!(name_and_hint("x", broken, 11).1, "not read");
        assert_eq!(name_and_hint("x", broken, 10).1, "");
        let said = "Deploy the app to the staging servers";
        assert_eq!(
            name_and_hint("deploy", said, 30).1,
            "Deploy the app to the…"
        );
        assert_eq!(name_and_hint("deploy", said, 29).1, "Deploy the app to…");
        assert_eq!(name_and_hint("deploy", said, 15).1, "Deploy…");
        assert_eq!(name_and_hint("deploy", said, 14).1, "");
        for room in 0..60 {
            for hint in ["feedback", settings, said, "not read · too large"] {
                let (_, shown) = name_and_hint(name, hint, room);
                if shown.is_empty() {
                    continue;
                }
                let whole_words = shown.trim_end_matches(MORE_WORDS);
                assert!(
                    hint.starts_with(whole_words),
                    "{hint:?} in {room}: {shown:?}"
                );
                let next = hint[whole_words.len()..].chars().next();
                assert!(
                    matches!(next, None | Some(' ')),
                    "{hint:?} in {room}: {shown:?} cuts a word"
                );
            }
        }
    }

    #[test]
    fn a_long_description_stops_after_six_lines_with_a_mark() {
        let desc = "word ".repeat(200);
        let lines = description(desc.trim(), 20);
        assert_eq!(lines.len(), DESC_LINES);
        assert!(lines.last().unwrap().ends_with('…'));
        assert!(lines.iter().all(|line| util::width(line) <= 20));
        assert_eq!(description("short", 20), ["short"]);
    }

    #[test]
    fn the_place_names_one_line_alone_and_several_as_a_range() {
        assert_eq!(lines_shown(9, 33, 62), "lines 9–33 of 62");
        assert_eq!(lines_shown(4, 4, 4), "line 4 of 4");
        assert_eq!(digits_for(7), 4);
        assert_eq!(digits_for(123_456), 6);
    }

    #[test]
    fn a_fact_gives_way_a_whole_part_then_a_whole_word_and_says_there_is_more() {
        let sections = "No comments in code · How changes land · Releases · 2 more";
        assert_eq!(fact_within(sections, 80), sections);
        assert_eq!(
            fact_within(sections, 45),
            "No comments in code · How changes land · …"
        );
        assert_eq!(fact_within(sections, 30), "No comments in code · …");
        assert_eq!(fact_within(sections, 22), "No comments in code…");
        assert_eq!(fact_within(sections, 18), "No comments in…");
        assert_eq!(fact_within(sections, 4), "No…");
        let wide = "日本語の見出し · Résumé détaillé";
        assert_eq!(fact_within(wide, 18), "日本語の見出し · …");
        assert_eq!(fact_within(wide, 15), "日本語の見出し…");
        assert_eq!(fact_within(wide, 13), "日本語の見出…");
        let accented = "Re\u{301}sume\u{301} de\u{301}taille\u{301}";
        assert_eq!(fact_within(accented, 15), accented);
        assert_eq!(fact_within(accented, 14), "Re\u{301}sume\u{301}…");
        for room in 0..70 {
            for fact in [sections, wide, accented] {
                let shown = fact_within(fact, room);
                assert!(util::width(&shown) <= room, "{fact:?} in {room}: {shown:?}");
            }
        }
    }
}
