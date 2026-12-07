use std::path::PathBuf;

use crate::app::App;
use crate::git::branch::Deletion;
use crate::git::conflict::InConflict;
use crate::status::Discard;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    pub path: PathBuf,
    pub name: String,
    pub folder: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Discard(Discard),
    Resolve(InConflict),
    Switch {
        branch: String,
    },
    Merge {
        branch: String,
        into: String,
        agent_working: bool,
    },
    Delete(Deletion),
    Open(Opening),
}

impl Ask {
    pub fn title(&self) -> &'static str {
        match self {
            Ask::Discard(_) => "discard",
            Ask::Resolve(_) => "resolve",
            Ask::Switch { .. } => "switch",
            Ask::Merge { .. } => "merge",
            Ask::Delete(_) => "delete",
            Ask::Open(_) => "open",
        }
    }

    pub fn question(&self) -> String {
        match self {
            Ask::Discard(discard) => discard.question(),
            Ask::Resolve(entry) => format!(
                "{} still has conflict marks. Mark it as resolved anyway?",
                entry.path()
            ),
            Ask::Switch { branch } => format!("switch to {branch} while the agent is working?"),
            Ask::Merge { branch, into, .. } => format!("merge {branch} into {into}?"),
            Ask::Delete(deletion) => format!("delete the branch {}?", deletion.branch),
            Ask::Open(opening) => format!("open {} in its own application?", opening.name),
        }
    }

    pub fn caution(&self) -> Option<String> {
        match self {
            Ask::Discard(_) => Some("this cannot be undone".into()),
            Ask::Resolve(_) => None,
            Ask::Switch { .. } => {
                Some("the agent is working here: switching moves the files under it".into())
            }
            Ask::Merge { agent_working, .. } => agent_working
                .then(|| "the agent is working here: merging changes the files under it".into()),
            Ask::Delete(deletion) => match deletion.only_here {
                0 => None,
                1 => {
                    Some("1 commit exists only on this branch and would become unreachable".into())
                }
                many => Some(format!(
                    "{many} commits exist only on this branch and would become unreachable"
                )),
            },
            Ask::Open(opening) => Some(match opening.folder {
                true => "the system may run this folder instead of showing it".into(),
                false => "the system may run this file instead of showing it".into(),
            }),
        }
    }

    pub fn verb(&self) -> &'static str {
        match self {
            Ask::Discard(discard) => discard.verb(),
            Ask::Resolve(_) => "marks it resolved",
            Ask::Switch { .. } => "switches",
            Ask::Merge { .. } => "merges",
            Ask::Delete(_) => "deletes",
            Ask::Open(_) => "opens",
        }
    }

    pub fn declined(&self) -> &'static str {
        match self {
            Ask::Discard(_) => "nothing discarded",
            Ask::Resolve(_) => "nothing marked as resolved",
            Ask::Switch { .. } => "nothing switched",
            Ask::Merge { .. } => "nothing merged",
            Ask::Delete(_) => "nothing deleted",
            Ask::Open(_) => "nothing opened",
        }
    }
}

impl App {
    pub fn answer(&mut self, yes: bool) -> Option<PathBuf> {
        let asked = self.confirm.take()?;
        if !yes {
            self.message = Some(asked.declined().into());
            return None;
        }
        match asked {
            Ask::Discard(discard) => self.discard(&discard),
            Ask::Resolve(entry) => self.resolve(&entry),
            Ask::Switch { branch } => self.switch_to(&branch),
            Ask::Merge { branch, .. } => self.merge(&branch),
            Ask::Delete(deletion) => self.delete(&deletion),
            Ask::Open(opening) => return Some(opening.path),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deleting(only_here: usize) -> Ask {
        Ask::Delete(Deletion {
            branch: "feat/x".into(),
            tip: "a384f27".into(),
            only_here,
        })
    }

    #[test]
    fn a_delete_question_says_what_would_be_lost() {
        let safe = deleting(0);
        assert_eq!(safe.question(), "delete the branch feat/x?");
        assert_eq!(safe.caution(), None);
        assert_eq!((safe.title(), safe.verb()), ("delete", "deletes"));
        assert_eq!(
            deleting(1).caution().as_deref(),
            Some("1 commit exists only on this branch and would become unreachable")
        );
        assert_eq!(
            deleting(12).caution().as_deref(),
            Some("12 commits exist only on this branch and would become unreachable")
        );
        assert_eq!(deleting(12).declined(), "nothing deleted");
    }

    #[test]
    fn a_merge_question_names_both_branches() {
        let merge = |agent_working| Ask::Merge {
            branch: "feat/x".into(),
            into: "main".into(),
            agent_working,
        };
        assert_eq!(merge(false).question(), "merge feat/x into main?");
        assert_eq!(merge(false).caution(), None);
        assert!(merge(true).caution().unwrap().contains("agent is working"));
        assert_eq!(
            (merge(false).title(), merge(false).verb()),
            ("merge", "merges")
        );
        assert_eq!(merge(true).declined(), "nothing merged");
    }

    #[test]
    fn an_open_question_names_the_file_and_warns_it_may_run() {
        let opening = |folder| {
            Ask::Open(Opening {
                path: PathBuf::from("/repo/install.sh"),
                name: "install.sh".into(),
                folder,
            })
        };
        let file = opening(false);
        assert_eq!(file.question(), "open install.sh in its own application?");
        assert_eq!(
            file.caution().as_deref(),
            Some("the system may run this file instead of showing it")
        );
        assert_eq!(
            (file.title(), file.verb(), file.declined()),
            ("open", "opens", "nothing opened")
        );
        assert!(opening(true).caution().unwrap().contains("this folder"));
    }

    #[test]
    fn a_resolve_question_names_the_file_that_still_has_conflict_marks() {
        let asked = Ask::Resolve(InConflict {
            file: crate::git::diff::unchanged("src/f.txt"),
            conflict: crate::git::conflict::Conflict::BothChanged,
            in_folder: true,
        });
        assert_eq!(
            asked.question(),
            "src/f.txt still has conflict marks. Mark it as resolved anyway?"
        );
        assert_eq!(asked.caution(), None);
        assert_eq!(
            (asked.title(), asked.verb(), asked.declined()),
            ("resolve", "marks it resolved", "nothing marked as resolved")
        );
    }

    #[test]
    fn a_switch_question_says_the_agent_is_working() {
        let switch = Ask::Switch {
            branch: "feat/x".into(),
        };
        assert_eq!(
            switch.question(),
            "switch to feat/x while the agent is working?"
        );
        assert_eq!(
            switch.caution().as_deref(),
            Some("the agent is working here: switching moves the files under it")
        );
        assert_eq!(
            (switch.title(), switch.verb(), switch.declined()),
            ("switch", "switches", "nothing switched")
        );
    }
}
