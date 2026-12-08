use crate::app::{App, View};
use crate::util;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Status,
    Review,
    History,
    FileHistory,
    Branches,
    Worktrees,
}

impl Page {
    pub fn of(app: &App) -> Option<Page> {
        match app.page() {
            View::Status => Some(Page::Status),
            View::Changes => Some(Page::Review),
            View::History if app.file_history.is_some() => Some(Page::FileHistory),
            View::History => Some(Page::History),
            View::Branches => Some(Page::Branches),
            View::Worktrees => Some(Page::Worktrees),
            View::Files | View::Custom | View::Blame => None,
        }
    }

    pub fn read_again(self, found: usize) -> String {
        let (one, many) = match self {
            Page::Status | Page::Review => ("file", "files"),
            Page::History | Page::FileHistory => ("commit", "commits"),
            Page::Branches => ("branch", "branches"),
            Page::Worktrees => ("worktree", "worktrees"),
        };
        format!("read {} again", util::plural(found, one, many))
    }

    fn needs_a_working_folder(self) -> bool {
        matches!(self, Page::Status | Page::Review)
    }

    fn reads_on_the_key_thread(self) -> bool {
        matches!(self, Page::Status | Page::Review | Page::Branches)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReadAgain {
    asked: bool,
}

impl ReadAgain {
    fn ask(&mut self) -> bool {
        !std::mem::replace(&mut self.asked, true)
    }

    pub fn answered(&mut self) -> bool {
        std::mem::take(&mut self.asked)
    }

    fn is_out(&self) -> bool {
        self.asked
    }
}

impl App {
    pub fn reads_again_here(&self) -> bool {
        Page::of(self).is_some()
    }

    pub fn read_on_the_key_thread(&self) -> bool {
        self.key_thread_read.is_out()
    }

    pub(crate) fn keys_typed_after_the_read(&mut self) {
        self.key_thread_read.answered();
    }

    pub(crate) fn says_a_key_was_not_taken(&self) -> bool {
        self.message
            .as_deref()
            .is_some_and(|said| said.ends_with(crate::keys::NOT_TAKEN_WHILE_IT_READ))
    }

    pub fn read_again(&mut self) -> bool {
        let Some(page) = Page::of(self) else {
            return false;
        };
        let Some(opened) = self.opened() else {
            return false;
        };
        if opened.bare && page.needs_a_working_folder() {
            return false;
        }
        if self.key_thread_read.is_out() || self.asked_on(page).is_some_and(|asked| asked.is_out())
        {
            return false;
        }
        self.rediscover();
        if self.repo.is_none() {
            return true;
        }
        if let Some(asked) = self.asked_on(page) {
            asked.ask();
        }
        if page.reads_on_the_key_thread() {
            self.key_thread_read.ask();
        }
        match page {
            Page::Status => {
                self.status_read_again();
                self.say_the_status_was_read_again();
            }
            Page::Review => {
                self.status_read_again();
                self.read_changes();
            }
            Page::History => self.request_history(),
            Page::FileHistory => self.request_file_history(),
            Page::Branches => {
                self.status_read_again();
                self.reload_branches(None);
                self.say_the_branches_were_read_again();
            }
            Page::Worktrees => self.worktrees_entered(),
        }
        self.drain_if_sync();
        true
    }

    fn asked_on(&mut self, page: Page) -> Option<&mut ReadAgain> {
        match page {
            Page::Status | Page::Branches => None,
            Page::Review => Some(&mut self.changes.again),
            Page::History => Some(&mut self.history.again),
            Page::FileHistory => self.file_history.as_mut().map(|file| &mut file.log.again),
            Page::Worktrees => Some(&mut self.worktrees.again),
        }
    }

    fn status_read_again(&mut self) {
        let place = self.status.place_as_it_is();
        self.reload_status();
        self.status.restore(&place);
    }

    fn say_the_status_was_read_again(&mut self) {
        if self.status.error.is_none() {
            self.message = Some(Page::Status.read_again(self.status.changed_files()));
        }
    }

    fn say_the_branches_were_read_again(&mut self) {
        if self.branches.error.is_none() {
            self.message = Some(Page::Branches.read_again(self.branches.local.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_again_says_how_many_of_what_the_page_lists() {
        assert_eq!(Page::Worktrees.read_again(0), "read 0 worktrees again");
        assert_eq!(Page::Worktrees.read_again(1), "read 1 worktree again");
        assert_eq!(Page::Worktrees.read_again(2), "read 2 worktrees again");
        assert_eq!(Page::Status.read_again(1), "read 1 file again");
        assert_eq!(Page::Review.read_again(3), "read 3 files again");
        assert_eq!(Page::History.read_again(1), "read 1 commit again");
        assert_eq!(Page::FileHistory.read_again(12), "read 12 commits again");
        assert_eq!(Page::Branches.read_again(1), "read 1 branch again");
        assert_eq!(Page::Branches.read_again(4), "read 4 branches again");
    }

    #[test]
    fn a_read_asked_for_again_waits_for_its_answer_before_another_is_asked() {
        let mut again = ReadAgain::default();
        assert!(!again.answered(), "nothing was asked");
        assert!(again.ask());
        assert!(again.is_out());
        assert!(!again.ask(), "a second ask while the first is out");
        assert!(again.answered());
        assert!(!again.is_out());
        assert!(!again.answered(), "answered once");
        assert!(again.ask());
    }

    #[test]
    fn status_review_and_branches_read_on_the_key_thread_and_the_rest_elsewhere() {
        let on_the_key_thread = [Page::Status, Page::Review, Page::Branches];
        for page in on_the_key_thread {
            assert!(page.reads_on_the_key_thread(), "{page:?}");
        }
        for page in [Page::History, Page::FileHistory, Page::Worktrees] {
            assert!(!page.reads_on_the_key_thread(), "{page:?}");
        }
    }
}
