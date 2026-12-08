use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use unicode_width::UnicodeWidthStr;

pub fn fnv64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub fn fnv_hex(bytes: &[u8]) -> String {
    format!("{:016x}", fnv64(bytes))
}

static FIXED_NOW: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static FORCE_UTC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn freeze_time(now: i64) {
    FIXED_NOW.store(now, std::sync::atomic::Ordering::Relaxed);
    FORCE_UTC.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn now_unix() -> i64 {
    let fixed = FIXED_NOW.load(std::sync::atomic::Ordering::Relaxed);
    if fixed != 0 {
        return fixed;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub fn ago(then: i64, now: i64) -> String {
    let secs = now.saturating_sub(then).max(0);
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3600)
    } else if secs < 86_400 * 60 {
        format!("{}d", secs / 86_400)
    } else if secs < 86_400 * 730 {
        format!("{}mo", secs / (86_400 * 30))
    } else {
        format!("{}y", secs / (86_400 * 365))
    }
}

pub fn ago_in_words(then: i64, now: i64) -> String {
    let secs = now.saturating_sub(then).max(0);
    let (n, one, many) = if secs < 60 {
        return "just now".to_string();
    } else if secs < 3600 {
        (secs / 60, "minute", "minutes")
    } else if secs < 86_400 {
        (secs / 3600, "hour", "hours")
    } else if secs < 86_400 * 60 {
        (secs / 86_400, "day", "days")
    } else if secs < 86_400 * 730 {
        (secs / (86_400 * 30), "month", "months")
    } else {
        (secs / (86_400 * 365), "year", "years")
    };
    format!("{} ago", plural(n as usize, one, many))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

fn convert_time(unix: i64) -> Option<LocalTime> {
    let utc = FORCE_UTC.load(std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let t: libc::time_t = unix as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        let res = if utc {
            libc::gmtime_r(&t, &mut tm)
        } else {
            libc::localtime_r(&t, &mut tm)
        };
        if res.is_null() {
            return None;
        }
        Some(LocalTime {
            year: tm.tm_year + 1900,
            month: (tm.tm_mon + 1) as u32,
            day: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            minute: tm.tm_min as u32,
        })
    }
}

pub fn local_time(unix: i64) -> LocalTime {
    convert_time(unix).unwrap_or(LocalTime {
        year: 1970,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
    })
}

pub fn clock(unix: i64) -> String {
    let t = local_time(unix);
    let (h, suffix) = match t.hour {
        0 => (12, "AM"),
        1..=11 => (t.hour, "AM"),
        12 => (12, "PM"),
        _ => (t.hour - 12, "PM"),
    };
    format!("{h}:{:02} {suffix}", t.minute)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn date_time(unix: i64) -> String {
    let t = local_time(unix);
    let month = MONTHS[(t.month.clamp(1, 12) - 1) as usize];
    format!("{} {} {}, {}", t.day, month, t.year, clock(unix))
}

pub fn date(unix: i64) -> String {
    let Some(t) = convert_time(unix) else {
        return "?".to_string();
    };
    let month = MONTHS[(t.month.clamp(1, 12) - 1) as usize];
    format!("{} {} {}", t.day, month, t.year)
}

pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

pub fn char_width(c: char) -> usize {
    width(c.encode_utf8(&mut [0; 4]))
}

fn ended_with_ellipsis(mut kept: String, max: usize) -> String {
    loop {
        kept.push('…');
        if width(&kept) <= max {
            return kept;
        }
        kept.pop();
        kept.pop();
    }
}

fn begun_with_ellipsis(s: &str, mut start: usize, max: usize) -> String {
    loop {
        let shown = format!("…{}", &s[start..]);
        if width(&shown) <= max {
            return shown;
        }
        start += s[start..].chars().next().map_or(0, char::len_utf8);
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut kept = String::new();
    let mut used = 0;
    for c in s.chars() {
        let w = char_width(c);
        if used + w > max - 1 {
            break;
        }
        kept.push(c);
        used += w;
    }
    ended_with_ellipsis(kept, max)
}

pub fn truncate_left(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut start = s.len();
    let mut used = 0;
    for (at, c) in s.char_indices().rev() {
        let w = char_width(c);
        if used + w > max - 1 {
            break;
        }
        start = at;
        used += w;
    }
    begun_with_ellipsis(s, start, max)
}

fn tail_within(s: &str, room: usize) -> &str {
    let mut start = s.len();
    let mut used = 0;
    for (at, c) in s.char_indices().rev() {
        let w = char_width(c);
        if used + w > room {
            break;
        }
        start = at;
        used += w;
    }
    let mut tail = &s[start..];
    while width(tail) > room {
        let first = tail.chars().next().map_or(tail.len(), char::len_utf8);
        tail = &tail[first..];
    }
    tail
}

pub fn truncate_middle(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let tail = tail_within(s, (max - 1) / 2);
    let before_tail = &s[..s.len() - tail.len()];
    let mut head = String::new();
    for c in before_tail.chars() {
        head.push(c);
        if width(&format!("{head}…{tail}")) > max {
            head.pop();
            break;
        }
    }
    format!("{head}…{tail}")
}

pub fn path_end(path: &str, max: usize) -> Option<String> {
    if width(path) <= max {
        return Some(path.to_string());
    }
    path.match_indices('/')
        .map(|(at, _)| &path[at..])
        .filter(|tail| tail.len() > 1)
        .map(|tail| format!("…{tail}"))
        .find(|cut| width(cut) <= max)
}

pub fn path_within(path: &str, max: usize) -> String {
    path_end(path, max).unwrap_or_else(|| truncate_middle(path, max))
}

pub fn shortest_whole_name(path: &str) -> String {
    match path.trim_end_matches('/').contains('/') {
        true => format!("…/{}", file_name(path)),
        false => path.to_string(),
    }
}

pub fn pad(s: &str, w: usize) -> String {
    let t = truncate(s, w);
    let used = width(&t);
    format!("{t}{}", " ".repeat(w.saturating_sub(used)))
}

pub fn tilde(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home {
        if let Ok(rest) = path.strip_prefix(home) {
            if rest.as_os_str().is_empty() {
                return "~".to_string();
            }
            return format!("~/{}", rest.display());
        }
    }
    path.display().to_string()
}

fn without_the_last_slash(path: &str) -> &str {
    path.strip_suffix('/').unwrap_or(path)
}

pub fn parent_dir(file: &str) -> &str {
    without_the_last_slash(file)
        .rsplit_once('/')
        .map(|(d, _)| d)
        .unwrap_or("")
}

pub fn file_name(path: &str) -> &str {
    match without_the_last_slash(path).rfind('/') {
        Some(at) => &path[at + 1..],
        None => path,
    }
}

pub fn extension_of(name: &str) -> Option<String> {
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty() && !extension.is_empty()).then(|| extension.to_ascii_lowercase())
}

pub const CARRIAGE_RETURN: &str = "␍";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Returns {
    Dropped,
    Shown,
}

pub fn sanitize_line(s: &str) -> String {
    cleaned(s, Returns::Dropped)
}

pub fn file_text_line(s: &str) -> String {
    cleaned(s, Returns::Shown)
}

fn ends_the_line(rest: &str) -> bool {
    rest.bytes().all(|b| b == b'\n')
}

fn cleaned(s: &str, returns: Returns) -> String {
    let mut out = String::with_capacity(s.len());
    let mut col = 0;
    for (at, c) in s.char_indices() {
        if c == '\t' {
            let n = 4 - (col % 4);
            out.push_str(&" ".repeat(n));
            col += n;
        } else if c == '\r' && returns == Returns::Shown && !ends_the_line(&s[at + 1..]) {
            out.push_str(CARRIAGE_RETURN);
            col += 1;
        } else if c == '\r' || c == '\n' {
            continue;
        } else if c.is_control() {
            out.push('·');
            col += 1;
        } else {
            out.push(c);
            col += char_width(c);
        }
    }
    out
}

pub const IN_PLACE_OF_HIDDEN: char = '·';

const FORMAT_CHARACTERS: &[(char, char)] = &[
    ('\u{ad}', '\u{ad}'),
    ('\u{600}', '\u{605}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{6dd}', '\u{6dd}'),
    ('\u{70f}', '\u{70f}'),
    ('\u{890}', '\u{891}'),
    ('\u{8e2}', '\u{8e2}'),
    ('\u{180e}', '\u{180e}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2060}', '\u{2064}'),
    ('\u{2066}', '\u{206f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{fff9}', '\u{fffb}'),
    ('\u{110bd}', '\u{110bd}'),
    ('\u{110cd}', '\u{110cd}'),
    ('\u{13430}', '\u{1343f}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0001}', '\u{e0001}'),
    ('\u{e0020}', '\u{e007f}'),
];

const DEFAULT_IGNORABLE_CHARACTERS: &[(char, char)] = &[
    ('\u{ad}', '\u{ad}'),
    ('\u{34f}', '\u{34f}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{115f}', '\u{1160}'),
    ('\u{17b4}', '\u{17b5}'),
    ('\u{180b}', '\u{180f}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2060}', '\u{206f}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{fe00}', '\u{fe0f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{ffa0}', '\u{ffa0}'),
    ('\u{fff0}', '\u{fff8}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0000}', '\u{e0fff}'),
];

const LINE_AND_PARAGRAPH_SEPARATORS: &[(char, char)] = &[('\u{2028}', '\u{2029}')];

const SHOWN_JOINERS_AND_EMOJI_STYLE: [char; 3] = ['\u{200c}', '\u{200d}', '\u{fe0f}'];

fn in_ranges(ranges: &[(char, char)], c: char) -> bool {
    ranges
        .iter()
        .any(|(first, last)| (*first..=*last).contains(&c))
}

pub fn as_pasted(c: char) -> Option<char> {
    match c {
        '\t' => Some(' '),
        c if c.is_control() => None,
        c => Some(c),
    }
}

pub fn is_hidden_or_control(c: char) -> bool {
    if SHOWN_JOINERS_AND_EMOJI_STYLE.contains(&c) {
        return false;
    }
    c.is_control()
        || in_ranges(FORMAT_CHARACTERS, c)
        || in_ranges(DEFAULT_IGNORABLE_CHARACTERS, c)
        || in_ranges(LINE_AND_PARAGRAPH_SEPARATORS, c)
}

pub fn plain_line(s: &str) -> String {
    s.chars()
        .map(|c| {
            if is_hidden_or_control(c) {
                IN_PLACE_OF_HIDDEN
            } else {
                c
            }
        })
        .collect()
}

pub fn plain_lines(s: &str) -> String {
    s.split('\n').map(plain_line).collect::<Vec<_>>().join("\n")
}

pub fn is_hidden_in_a_name(c: char) -> bool {
    SHOWN_JOINERS_AND_EMOJI_STYLE.contains(&c)
        || is_hidden_or_control(c)
        || is_a_space_other_than_the_plain_one(c)
}

fn is_a_space_other_than_the_plain_one(c: char) -> bool {
    c.is_whitespace() && c != ' '
}

fn shown_part_of_a_name(part: &str) -> String {
    let leading = part.len() - part.trim_start_matches(char::is_whitespace).len();
    let inner_end = part
        .trim_end_matches(char::is_whitespace)
        .len()
        .max(leading);
    part.char_indices()
        .map(|(at, c)| {
            let at_an_end = at < leading || at >= inner_end;
            match at_an_end || is_hidden_in_a_name(c) {
                true => IN_PLACE_OF_HIDDEN,
                false => c,
            }
        })
        .collect()
}

pub fn shown_name(name: &str) -> String {
    name.split('/')
        .map(shown_part_of_a_name)
        .collect::<Vec<_>>()
        .join("/")
}

pub const BETWEEN_ROWS: char = '\0';

pub fn kept_apart(said: &str) -> String {
    said.split(['\n', BETWEEN_ROWS])
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join(&BETWEEN_ROWS.to_string())
}

pub fn rows_of_a_message(message: &str) -> String {
    message
        .split(BETWEEN_ROWS)
        .map(plain_line)
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {many}")
    }
}

pub fn fuzzy_score(needle: &str, hay: &str) -> Option<i64> {
    if needle.is_empty() {
        return Some(0);
    }
    let n: Vec<char> = needle.to_lowercase().chars().collect();
    let h: Vec<char> = hay.to_lowercase().chars().collect();
    let hay_lower: String = h.iter().collect();
    let needle_lower: String = n.iter().collect();
    if let Some(pos) = hay_lower.find(&needle_lower) {
        let exact = if hay_lower == needle_lower { 500 } else { 0 };
        return Some(1000 + exact - pos as i64 - (h.len() as i64 - n.len() as i64));
    }
    let mut score = 0i64;
    let mut hi = 0;
    let mut last = None;
    for c in &n {
        let mut found = false;
        while hi < h.len() {
            if h[hi] == *c {
                if let Some(l) = last {
                    if hi == l + 1 {
                        score += 5;
                    }
                }
                last = Some(hi);
                hi += 1;
                found = true;
                break;
            }
            hi += 1;
        }
        if !found {
            return None;
        }
        score += 1;
    }
    Some(score - h.len() as i64 / 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_git_said_keeps_its_lines_apart_and_a_name_keeps_its_line_break_shown() {
        let said = kept_apart("error: the following file has staged content\n\n  f\r\n");
        assert_eq!(said, "error: the following file has staged content\0  f");
        assert_eq!(
            rows_of_a_message(&said),
            "error: the following file has staged content\n  f"
        );
        assert_eq!(
            rows_of_a_message("staged a\nb.txt\u{202e}"),
            "staged a·b.txt·",
            "a line break in a name is not a new row"
        );
    }

    #[test]
    fn keeping_lines_apart_a_second_time_changes_nothing() {
        let said = "fatal: cannot switch branch while merging\nConsider \"git merge --quit\" or \"git worktree add\".\n";
        let once = kept_apart(said);
        assert_eq!(
            once,
            "fatal: cannot switch branch while merging\0Consider \"git merge --quit\" or \"git worktree add\"."
        );
        assert_eq!(kept_apart(&once), once);
        assert_eq!(kept_apart(&kept_apart(&once)), once);
        assert_eq!(kept_apart("a\0\0b\r\n\0"), "a\0b");
        assert_eq!(rows_of_a_message(&kept_apart(&once)).lines().count(), 2);
    }

    #[test]
    fn fnv_is_stable() {
        assert_eq!(fnv_hex(b"codemap"), fnv_hex(b"codemap"));
        assert_ne!(fnv64(b"a"), fnv64(b"b"));
    }

    #[test]
    fn a_repository_git_lists_with_a_slash_keeps_it_on_its_name() {
        let split = |path| (parent_dir(path), file_name(path));
        assert_eq!(split("src/app.rs"), ("src", "app.rs"));
        assert_eq!(split("app.rs"), ("", "app.rs"));
        assert_eq!(split("nested/"), ("", "nested/"));
        assert_eq!(split("vendor/nested/"), ("vendor", "nested/"));
        assert_eq!(split("a/b/c"), ("a/b", "c"));
        assert_eq!(split(""), ("", ""));
        assert_eq!(split("/"), ("", "/"));
    }

    #[test]
    fn truncation_keeps_width() {
        assert_eq!(truncate("hello world", 5), "hell…");
        assert_eq!(truncate("hi", 5), "hi");
        assert_eq!(width(&pad("ab", 4)), 4);
        assert_eq!(truncate_left("src/very/long/path.rs", 10), "…g/path.rs");
        assert!(width(&truncate_left("src/very/long/path.rs", 10)) <= 10);
    }

    const AWKWARD: [&str; 14] = [
        "⚠️ fix the build",
        "fix ⚠️",
        "✔️✔️✔️✔️✔️✔️",
        "1️⃣ first",
        "日本語のテキスト",
        "👩‍👩‍👧 family",
        "👍🏽 ok",
        "🇯🇵🇺🇸🇫🇷",
        "⌚︎ text style",
        "e\u{301}te\u{301}",
        "a\r\nb\r\nc",
        "\u{1b}[31mred\u{1b}[0m",
        "\u{0}\u{7f}\u{9f} control",
        "لا لا لا",
    ];

    #[test]
    fn truncated_and_padded_text_fits_the_width_it_is_measured_with() {
        for s in AWKWARD {
            for max in 0..=width(s) + 2 {
                let cut = truncate(s, max);
                let left = truncate_left(s, max);
                let middle = truncate_middle(s, max);
                let padded = pad(s, max);
                assert!(width(&cut) <= max, "truncate({s:?}, {max}) = {cut:?}");
                assert!(
                    width(&left) <= max,
                    "truncate_left({s:?}, {max}) = {left:?}"
                );
                assert!(
                    width(&middle) <= max,
                    "truncate_middle({s:?}, {max}) = {middle:?}"
                );
                assert_eq!(width(&padded), max, "pad({s:?}, {max}) = {padded:?}");
            }
        }
    }

    #[test]
    fn a_name_cut_in_its_middle_keeps_its_start_and_its_end() {
        let branch = "feature/a-rather-long-branch-name";
        assert_eq!(truncate_middle(branch, 40), branch);
        assert_eq!(truncate_middle(branch, 15), "feature…ch-name");
        assert_eq!(truncate_middle(branch, 16), "feature/…ch-name");
        assert_eq!(truncate_middle(branch, 3), "f…e");
        assert_eq!(truncate_middle(branch, 1), "…");
        assert_eq!(truncate_middle(branch, 0), "");
        assert_eq!(truncate_middle("日本語のブランチ", 9), "日本…ンチ");
    }

    #[test]
    fn a_path_is_cut_at_a_folder_and_a_name_with_no_folder_in_its_middle() {
        assert_eq!(path_within("docs/keys.md", 12), "docs/keys.md");
        assert_eq!(path_within("docs/keys.md", 9), "…/keys.md");
        assert_eq!(path_within("CHANGELOG.md", 12), "CHANGELOG.md");
        assert_eq!(path_within("CHANGELOG.md", 8), "CHAN….md");
        assert_eq!(path_within("src/again.rs", 8), "src/….rs");
        for path in ["CHANGELOG.md", "src/again.rs", "a/b/SECURITY.md"] {
            for max in 0..20 {
                let cut = path_within(path, max);
                assert!(width(&cut) <= max, "{path:?} in {max}: {cut:?}");
                let starts_inside_a_name = cut.starts_with('…') && !cut.starts_with("…/");
                assert!(
                    max < 2 || !starts_inside_a_name,
                    "{path:?} in {max}: {cut:?}"
                );
            }
        }
        assert_eq!(shortest_whole_name("CHANGELOG.md"), "CHANGELOG.md");
        assert_eq!(shortest_whole_name("src/ui/history.rs"), "…/history.rs");
        assert_eq!(shortest_whole_name("nested/"), "nested/");
        assert_eq!(shortest_whole_name("a/nested/"), "…/nested/");
    }

    #[test]
    fn an_emoji_with_its_presentation_selector_counts_two_columns() {
        assert_eq!(width("⚠️ fix"), 6);
        assert_eq!(truncate("⚠️ fix", 4), "⚠️ …");
        assert_eq!(truncate("⚠️ fix", 3), "⚠️…");
        assert_eq!(truncate("⚠️ fix", 2), "⚠…");
        assert_eq!(truncate_left("fix ⚠️", 3), "…⚠️");
        assert_eq!(pad("⚠️ fix", 4), "⚠️ …");
        assert_eq!(pad("⚠️", 3), "⚠️ ");
    }

    #[test]
    fn a_control_character_counts_as_wide_as_the_layout_measures_it() {
        assert_eq!(char_width('\u{1b}'), width("\u{1b}"));
        assert_eq!(truncate("a\u{1b}bcdef", 4), "a\u{1b}b…");
    }

    #[test]
    fn plain_text_keeps_letters_joiners_and_only_its_own_line_breaks() {
        assert_eq!(plain_line("a\x1b[201~\r\n\t\u{7f}\u{9b}b"), "a·[201~·····b");
        assert_eq!(
            plain_line("x\u{202e}y\u{2066}z\u{200b}w\u{feff}"),
            "x·y·z·w·"
        );
        assert_eq!(plain_line("\u{e0041}\u{2028}\u{ad}"), "···");
        assert_eq!(
            plain_line("👩\u{200d}💻 café ناصر\u{200c}ی"),
            "👩\u{200d}💻 café ناصر\u{200c}ی"
        );
        assert_eq!(plain_lines("one\r\ntwo\n\x1b"), "one·\ntwo\n·");
        assert!(!is_hidden_or_control('\u{200d}'));
        assert!(is_hidden_or_control('\u{85}'));
    }

    #[test]
    fn default_ignorable_characters_are_hidden_but_emoji_presentation_is_kept() {
        let ignorable = [
            '\u{34f}',
            '\u{115f}',
            '\u{1160}',
            '\u{17b4}',
            '\u{17b5}',
            '\u{180b}',
            '\u{180f}',
            '\u{2065}',
            '\u{3164}',
            '\u{fe00}',
            '\u{fe0e}',
            '\u{ffa0}',
            '\u{fff0}',
            '\u{e0000}',
            '\u{e0002}',
            '\u{e0080}',
            '\u{e0100}',
            '\u{e01ef}',
            '\u{e0fff}',
        ];
        for c in ignorable {
            assert!(is_hidden_or_control(c), "U+{:04X}", c as u32);
        }
        assert_eq!(plain_line("❤\u{fe0f} a\u{fe00}b"), "❤\u{fe0f} a·b");
        for kept in ['\u{200c}', '\u{200d}', '\u{fe0f}', 'ㄱ', 'a', ' '] {
            assert!(!is_hidden_or_control(kept), "U+{:04X}", kept as u32);
        }
    }

    fn every_char_of(ranges: &[(char, char)]) -> Vec<char> {
        ranges
            .iter()
            .flat_map(|(first, last)| *first..=*last)
            .collect()
    }

    #[test]
    fn a_space_other_than_the_plain_one_shows_as_a_dot_inside_a_name() {
        let spaces = [
            ('\u{a0}', '\u{a0}'),
            ('\u{1680}', '\u{1680}'),
            ('\u{2000}', '\u{200a}'),
            ('\u{202f}', '\u{202f}'),
            ('\u{205f}', '\u{205f}'),
            ('\u{3000}', '\u{3000}'),
        ];
        for c in every_char_of(&spaces) {
            assert!(c.is_whitespace(), "U+{:04X}", c as u32);
            assert_eq!(
                shown_name(&format!("a{c}b.txt")),
                "a·b.txt",
                "U+{:04X}",
                c as u32
            );
        }
        assert_eq!(shown_name("a b.txt"), "a b.txt");
        assert_eq!(
            shown_name("Screenshot at 10.00\u{202f}AM.png"),
            "Screenshot at 10.00·AM.png"
        );
    }

    #[test]
    fn a_name_shows_every_format_zero_width_and_control_character_as_a_dot() {
        let mut class: Vec<char> = (char::MIN..=char::MAX).filter(|c| c.is_control()).collect();
        class.extend(every_char_of(FORMAT_CHARACTERS));
        class.extend(every_char_of(DEFAULT_IGNORABLE_CHARACTERS));
        class.extend(every_char_of(LINE_AND_PARAGRAPH_SEPARATORS));
        class.extend(SHOWN_JOINERS_AND_EMOJI_STYLE);
        for c in class {
            assert!(is_hidden_in_a_name(c), "U+{:04X}", c as u32);
            assert_eq!(
                shown_name(&format!("a{c}b.txt")),
                "a·b.txt",
                "U+{:04X}",
                c as u32
            );
        }
        assert_eq!(shown_name("a\u{200c}b.txt"), "a·b.txt");
        assert_eq!(shown_name("x\u{202e}txt.exe"), "x·txt.exe");
        assert_eq!(shown_name("tab\there.txt"), "tab·here.txt");
        assert_eq!(shown_name("wt\nsecond line"), "wt·second line");
        assert_eq!(shown_name("👩\u{200d}💻.txt"), "👩·💻.txt");
        for kept in ["café.txt", "cafe\u{301}.txt", "日本語.md", "a b.txt"] {
            assert_eq!(shown_name(kept), kept);
        }
    }

    #[test]
    fn a_space_at_either_end_of_a_part_of_a_name_shows_as_a_dot() {
        for (name, shown) in [
            ("end ", "end·"),
            (" lead.txt", "·lead.txt"),
            ("  two  ", "··two··"),
            ("   ", "···"),
            ("dir /f.txt", "dir·/f.txt"),
            ("a/ b /c", "a/·b·/c"),
            ("\u{a0}nbsp\u{3000}", "·nbsp·"),
            ("in the middle.txt", "in the middle.txt"),
            ("nested/", "nested/"),
            ("/etc/x", "/etc/x"),
            ("", ""),
        ] {
            assert_eq!(shown_name(name), shown, "{name:?}");
            assert_eq!(shown_name(shown), shown, "{name:?} a second time");
        }
    }

    #[test]
    fn ago_units() {
        assert_eq!(ago(0, 30), "30s");
        assert_eq!(ago(0, 120), "2m");
        assert_eq!(ago(0, 7200), "2h");
        assert_eq!(ago(0, 86_400 * 3), "3d");
        assert_eq!(
            ago(i64::MIN, i64::MAX),
            format!("{}y", i64::MAX / (86_400 * 365))
        );
        assert_eq!(ago(i64::MAX, 0), "0s");
    }

    #[test]
    fn ago_in_words_counts_the_largest_unit() {
        assert_eq!(ago_in_words(0, 30), "just now");
        assert_eq!(ago_in_words(0, 60), "1 minute ago");
        assert_eq!(ago_in_words(0, 7200), "2 hours ago");
        assert_eq!(ago_in_words(0, 86_400 * 2), "2 days ago");
        assert_eq!(ago_in_words(0, 86_400 * 70), "2 months ago");
        assert_eq!(ago_in_words(0, 86_400 * 800), "2 years ago");
        assert_eq!(ago_in_words(100, 0), "just now");
        assert!(ago_in_words(i64::MIN, i64::MAX).ends_with("years ago"));
    }

    #[test]
    fn an_extension_is_what_follows_the_last_dot_of_a_name_with_a_stem() {
        assert_eq!(extension_of("photo.PNG").as_deref(), Some("png"));
        assert_eq!(
            extension_of("report.pdf.command").as_deref(),
            Some("command")
        );
        assert_eq!(extension_of("report.pdf ").as_deref(), Some("pdf "));
        assert_eq!(extension_of("report.pdf."), None);
        assert_eq!(extension_of(".bashrc"), None);
        assert_eq!(extension_of("..."), None);
        assert_eq!(extension_of("Makefile"), None);
        assert_eq!(extension_of("x.m\u{212a}v").as_deref(), Some("m\u{212a}v"));
    }

    #[test]
    fn fuzzy_prefers_substring() {
        let a = fuzzy_score("sel", "selector").unwrap();
        let b = fuzzy_score("sel", "some_else_long").unwrap();
        assert!(a > b);
        assert!(fuzzy_score("xyz", "selector").is_none());
    }

    #[test]
    fn plural_says_one_thing_only_for_one() {
        assert_eq!(plural(0, "line", "lines"), "0 lines");
        assert_eq!(plural(1, "line", "lines"), "1 line");
        assert_eq!(plural(2, "line", "lines"), "2 lines");
    }

    #[test]
    fn a_carriage_return_inside_file_text_is_one_marked_cell() {
        for (raw, shown) in [
            ("alpha\rbeta", "alpha␍beta"),
            ("one\rtwo\rthree\r", "one␍two␍three"),
            ("ends\r", "ends"),
            ("ends\r\n", "ends"),
            ("two\r\r", "two␍"),
            ("\r\tx", "␍   x"),
            ("a\tb", "a   b"),
        ] {
            assert_eq!(file_text_line(raw), shown, "{raw:?}");
        }
        assert_eq!(width(&file_text_line("alpha\rbeta")), 10);
        assert_eq!(sanitize_line("alpha\rbeta"), "alphabeta");
    }
}
