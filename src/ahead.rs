use std::collections::VecDeque;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind};

use crate::app::{App, InputKind};
use crate::keys;

pub const Y_BEFORE_THE_QUESTION: &str = "y typed before the question was shown · nothing done";
pub const ENTER_BEFORE_THE_BOX: &str = "enter typed before the box was shown · nothing done";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Waits {
    #[default]
    ForKeys,
    ForAnAnswer,
    ForWordsThenEnter,
}

impl Waits {
    pub fn of(app: &App) -> Waits {
        let names_something = matches!(
            app.input.as_ref().map(|input| &input.kind),
            Some(InputKind::Comment { .. } | InputKind::BranchName)
        );
        if app.confirm.is_some() {
            Waits::ForAnAnswer
        } else if app.commit.open || names_something {
            Waits::ForWordsThenEnter
        } else {
            Waits::ForKeys
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    pub event: Event,
    pub during_a_read: bool,
}

impl Typed {
    pub fn now(event: Event) -> Typed {
        Typed {
            event,
            during_a_read: false,
        }
    }

    fn key(&self) -> Option<&KeyEvent> {
        match &self.event {
            Event::Key(key) => Some(key),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct TypedAhead {
    waiting: VecDeque<Typed>,
    last: Waits,
    unsaid: Option<&'static str>,
}

impl TypedAhead {
    pub fn take_next(&mut self) -> Option<Typed> {
        self.waiting.pop_front()
    }

    pub fn typed_during_a_read(&mut self, events: Vec<Event>) {
        self.waiting.extend(events.into_iter().map(|event| Typed {
            event,
            during_a_read: true,
        }));
    }

    pub fn before_the_frame<E>(
        &mut self,
        app: &mut App,
        typed_so_far: impl FnOnce() -> Result<Vec<Event>, E>,
    ) -> Result<bool, E> {
        let now = Waits::of(app);
        let opened = now != Waits::ForKeys && now != self.last;
        self.last = now;
        if !opened {
            return Ok(self.say_once_the_kept_keys_are_taken(app));
        }
        let mut typed: Vec<Typed> = self.waiting.drain(..).collect();
        typed.extend(typed_so_far()?.into_iter().map(Typed::now));
        let kept = self.kept_for_the_box(app, now, typed);
        self.waiting = kept.into();
        self.say_once_the_kept_keys_are_taken(app);
        Ok(true)
    }

    fn say_once_the_kept_keys_are_taken(&mut self, app: &mut App) -> bool {
        if !self.waiting.is_empty() {
            return false;
        }
        let Some(said) = self.unsaid.take() else {
            return false;
        };
        app.message = Some(said.into());
        true
    }

    fn kept_for_the_box(
        &mut self,
        app: &mut App,
        opened: Waits,
        mut typed: Vec<Typed>,
    ) -> Vec<Typed> {
        match opened {
            Waits::ForKeys => typed,
            Waits::ForAnAnswer => {
                if would_have_said_yes(&typed) {
                    app.message = Some(Y_BEFORE_THE_QUESTION.into());
                }
                Vec::new()
            }
            Waits::ForWordsThenEnter => {
                if cut_at_the_first_enter(&mut typed) {
                    self.unsaid = Some(ENTER_BEFORE_THE_BOX);
                }
                typed
            }
        }
    }
}

fn is_an_enter(key: &KeyEvent) -> bool {
    key.code == KeyCode::Enter && key.kind != KeyEventKind::Release
}

fn cut_at_the_first_enter(typed: &mut Vec<Typed>) -> bool {
    let enter = typed
        .iter()
        .position(|typed| typed.key().is_some_and(is_an_enter));
    if let Some(enter) = enter {
        typed.truncate(enter);
    }
    enter.is_some()
}

fn would_have_said_yes(typed: &[Typed]) -> bool {
    typed.iter().filter_map(Typed::key).any(keys::says_yes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn typed(codes: &[KeyCode]) -> Vec<Typed> {
        codes
            .iter()
            .map(|code| Typed::now(Event::Key(KeyEvent::new(*code, KeyModifiers::NONE))))
            .collect()
    }

    fn codes(typed: &[Typed]) -> Vec<KeyCode> {
        typed
            .iter()
            .filter_map(Typed::key)
            .map(|key| key.code)
            .collect()
    }

    #[test]
    fn an_enter_typed_before_a_box_was_shown_is_cut_with_all_that_follows_it() {
        let (f, x, j) = (KeyCode::Char('f'), KeyCode::Char('x'), KeyCode::Char('j'));
        let mut ahead = typed(&[f, x, KeyCode::Enter, j, KeyCode::Enter]);
        assert!(cut_at_the_first_enter(&mut ahead));
        assert_eq!(codes(&ahead), [f, x]);
        let mut words = typed(&[f, x]);
        assert!(!cut_at_the_first_enter(&mut words));
        assert_eq!(codes(&words), [f, x]);
    }

    #[test]
    fn a_released_enter_is_not_an_enter_typed() {
        let release = KeyEvent {
            kind: KeyEventKind::Release,
            ..KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        };
        let mut ahead = vec![Typed::now(Event::Key(release))];
        assert!(!cut_at_the_first_enter(&mut ahead));
        assert_eq!(ahead.len(), 1);
    }

    #[test]
    fn only_a_plain_y_pressed_among_the_keys_would_have_said_yes() {
        assert!(would_have_said_yes(&typed(&[
            KeyCode::Char('j'),
            KeyCode::Char('y')
        ])));
        assert!(!would_have_said_yes(&typed(&[
            KeyCode::Char('Y'),
            KeyCode::Enter
        ])));
        let ctrl_y = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL);
        assert!(!would_have_said_yes(&[Typed::now(Event::Key(ctrl_y))]));
        let pasted = Typed::now(Event::Paste("y".into()));
        assert!(!would_have_said_yes(&[pasted]));
        assert_eq!(Waits::default(), Waits::ForKeys);
    }
}
