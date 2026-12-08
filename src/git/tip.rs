use super::{Looking, RepoInfo};

const LOCAL: &str = "refs/heads/";
const BRANCH_FORMAT: &str = "--format=%(refname)%00%(objectname)%00%(authordate:raw)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(contents:subject)%00";
const BRANCH_FIELDS: usize = 6;
const LOG_FORMAT: &str = "--format=%H%x00%at%x00%s%x00";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LastCommit {
    pub sha: String,
    pub time: i64,
    pub subject: String,
}

impl LastCommit {
    pub fn short(&self) -> &str {
        self.sha
            .char_indices()
            .nth(7)
            .map_or(self.sha.as_str(), |(end, _)| &self.sha[..end])
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Track {
    pub name: String,
    pub ahead: usize,
    pub behind: usize,
    pub gone: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tip {
    pub last: Option<LastCommit>,
    pub upstream: Option<Track>,
}

fn count_after(track: &str, word: &str) -> usize {
    track
        .split(", ")
        .find_map(|part| part.strip_prefix(word))
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

fn one_line(text: &str) -> String {
    text.split(['\n', '\r']).collect::<Vec<_>>().join(" ")
}

fn seconds(raw: &str) -> i64 {
    raw.split_whitespace()
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn last_commit(sha: &str, time: &str, subject: &str) -> Option<LastCommit> {
    let sha = sha.trim();
    let named = !sha.is_empty() && sha.bytes().all(|b| b.is_ascii_hexdigit());
    named.then(|| LastCommit {
        sha: sha.to_string(),
        time: seconds(time),
        subject: one_line(subject),
    })
}

pub fn parse_branch(out: &str, branch: &str) -> Tip {
    let wanted = format!("{LOCAL}{branch}");
    let fields: Vec<&str> = out.split('\0').collect();
    for record in fields.chunks(BRANCH_FIELDS) {
        let [name, sha, time, upstream, track, subject] = record else {
            break;
        };
        if name.trim_start_matches('\n') != wanted {
            continue;
        }
        return Tip {
            last: last_commit(sha, time, subject),
            upstream: (!upstream.is_empty()).then(|| Track {
                name: one_line(upstream),
                ahead: count_after(track, "ahead "),
                behind: count_after(track, "behind "),
                gone: *track == "gone",
            }),
        };
    }
    Tip::default()
}

pub fn parse_log(out: &str) -> Tip {
    let mut fields = out.split('\0');
    let (Some(sha), Some(time), Some(subject)) = (fields.next(), fields.next(), fields.next())
    else {
        return Tip::default();
    };
    Tip {
        last: last_commit(sha, time, subject),
        upstream: None,
    }
}

fn read(looking: &Looking, branch: Option<&str>) -> Option<Tip> {
    match branch {
        Some(branch) => {
            let wanted = format!("{LOCAL}{branch}");
            let out = looking
                .run(&["for-each-ref", BRANCH_FORMAT, "--", &wanted])
                .ok()?;
            Some(parse_branch(&out, branch))
        }
        None => {
            let args = [
                "log",
                "-1",
                "-z",
                "--no-show-signature",
                LOG_FORMAT,
                "HEAD",
                "--",
            ];
            Some(parse_log(&looking.run(&args).ok()?))
        }
    }
}

pub fn tip(looking: &Looking, info: &RepoInfo) -> Tip {
    if info.is_empty() {
        return Tip::default();
    }
    read(looking, info.branch.as_deref()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_with_an_upstream_reads_its_last_commit_and_how_far_it_is() {
        let out = "refs/heads/feat/graph\x00001f3a9c2abcdef\x001796568737 +0530\0origin/feat/graph\0ahead 2, behind 1\0feat(git): draw one row per commit\0\n";
        let tip = parse_branch(out, "feat/graph");
        let last = tip.last.unwrap();
        assert_eq!(last.short(), "001f3a9");
        assert_eq!(last.time, 1_796_568_737);
        assert_eq!(last.subject, "feat(git): draw one row per commit");
        assert_eq!(
            tip.upstream,
            Some(Track {
                name: "origin/feat/graph".into(),
                ahead: 2,
                behind: 1,
                gone: false,
            })
        );
    }

    #[test]
    fn a_branch_without_an_upstream_or_with_a_gone_one() {
        let alone = "refs/heads/main\0abc123\x001700000000 +0000\0\0\0first\0\n";
        assert_eq!(parse_branch(alone, "main").upstream, None);
        let gone = "refs/heads/main\0abc123\x001700000000 +0000\0origin/main\0gone\0first\0\n";
        assert!(parse_branch(gone, "main").upstream.unwrap().gone);
    }

    #[test]
    fn only_the_branch_asked_for_is_read() {
        let out =
            "refs/heads/feat/a\0aaa111\x001\0\0\0a\0\nrefs/heads/feat\0bbb222\x002\0\0\0b\0\n";
        assert_eq!(parse_branch(out, "feat").last.unwrap().sha, "bbb222");
        assert_eq!(parse_branch(out, "other"), Tip::default());
    }

    #[test]
    fn a_detached_head_reads_its_commit_from_the_log() {
        let tip = parse_log("abc123def\x001700000000\0fix: a\nb\0");
        assert_eq!(tip.last.as_ref().unwrap().subject, "fix: a b");
        assert_eq!(tip.upstream, None);
    }

    #[test]
    fn broken_output_reads_as_nothing_known() {
        for out in ["", "\0", "refs/heads/main\0", "not hex\x001\0s\0"] {
            assert_eq!(parse_log(out).last, None, "{out:?}");
            assert_eq!(parse_branch(out, "main").last, None, "{out:?}");
        }
        let tip = parse_branch("refs/heads/main\0abc\0soon\0\0\0s\0", "main");
        assert_eq!(tip.last.unwrap().time, 0);
    }
}
