use std::time::Duration;

use crate::shortcuts::ProfileId;

const PREVIEW_DELAY: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WindowId(pub(crate) isize);

pub(crate) fn delivery_is_ready(
    destination: WindowId,
    foreground: Option<WindowId>,
    destination_exists: bool,
    control_down: bool,
) -> bool {
    foreground == Some(destination) && destination_exists && !control_down
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Key {
    LeftControl,
    RightControl,
    RightAlt,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Show {
        destination: WindowId,
        profile: ProfileId,
    },
    Hide,
    Confirm {
        destination: WindowId,
        profile: ProfileId,
        selected: usize,
    },
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    destination: WindowId,
    started_at: Duration,
}

#[derive(Clone, Copy, Debug)]
struct Preview {
    destination: WindowId,
    profile: ProfileId,
    engaged: bool,
    searching: bool,
    selected: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Session {
    left_control: bool,
    right_control: bool,
    right_alt: bool,
    pending: Option<Pending>,
    preview: Option<Preview>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum MonitorState {
    Running,
    #[default]
    Paused,
    Exited,
}

impl MonitorState {
    pub(crate) fn pause(&mut self) -> bool {
        if *self == Self::Running {
            *self = Self::Paused;
            true
        } else {
            false
        }
    }

    pub(crate) fn resume(&mut self) -> bool {
        if *self == Self::Paused {
            *self = Self::Running;
            true
        } else {
            false
        }
    }

    pub(crate) fn exit(&mut self) {
        *self = Self::Exited;
    }
}

impl Session {
    pub(crate) fn key_down(
        &mut self,
        key: Key,
        now: Duration,
        foreground: Option<WindowId>,
    ) -> Option<Action> {
        match key {
            Key::LeftControl | Key::RightControl => {
                let was_down = self.control_down();
                self.set_control(key, true);
                if !was_down && self.preview.is_none() {
                    self.pending = foreground.map(|destination| Pending {
                        destination,
                        started_at: now,
                    });
                }
                None
            }
            Key::RightAlt => {
                self.right_alt = true;
                self.cancel_pending();
                self.preview.take().map(|_| Action::Hide)
            }
            Key::Other => {
                self.cancel_pending();
                self.preview.take().map(|_| Action::Hide)
            }
        }
    }

    pub(crate) fn key_up(&mut self, key: Key) -> Option<Action> {
        match key {
            Key::LeftControl | Key::RightControl => {
                self.set_control(key, false);
                if !self.control_down() {
                    self.pending = None;
                    if self.preview.is_some_and(|preview| !preview.engaged) {
                        self.preview = None;
                        return Some(Action::Hide);
                    }
                }
            }
            Key::RightAlt => self.right_alt = false,
            Key::Other => {}
        }
        None
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn timer(
        &mut self,
        now: Duration,
        foreground: Option<WindowId>,
        destination_exists: bool,
        profile: ProfileId,
    ) -> Option<Action> {
        self.timer_with_delay(now, foreground, destination_exists, profile, PREVIEW_DELAY)
    }

    pub(crate) fn timer_with_delay(
        &mut self,
        now: Duration,
        foreground: Option<WindowId>,
        destination_exists: bool,
        profile: ProfileId,
        delay: Duration,
    ) -> Option<Action> {
        let pending = self.pending?;
        if !self.control_down() || self.right_alt || now.saturating_sub(pending.started_at) < delay
        {
            return None;
        }
        self.pending = None;
        if foreground != Some(pending.destination) || !destination_exists {
            return None;
        }
        self.preview = Some(Preview {
            destination: pending.destination,
            profile,
            engaged: false,
            searching: false,
            selected: 0,
        });
        Some(Action::Show {
            destination: pending.destination,
            profile,
        })
    }

    pub(crate) fn foreground_changed(
        &mut self,
        foreground: Option<WindowId>,
        destination_exists: bool,
    ) -> Option<Action> {
        let destination = self
            .preview
            .map(|preview| preview.destination)
            .or_else(|| self.pending.map(|pending| pending.destination));
        if destination.is_some_and(|target| foreground != Some(target) || !destination_exists) {
            let was_visible = self.preview.take().is_some();
            self.pending = None;
            return was_visible.then_some(Action::Hide);
        }
        None
    }

    pub(crate) fn selected(&self) -> Option<usize> {
        self.preview.map(|preview| preview.selected)
    }

    pub(crate) fn set_selected(&mut self, selected: usize, item_count: usize) -> Option<usize> {
        let preview = self.preview.as_mut()?;
        preview.engaged = true;
        preview.selected = if item_count == 0 {
            0
        } else {
            selected.min(item_count - 1)
        };
        (item_count != 0).then_some(preview.selected)
    }

    pub(crate) fn start_search(&mut self) -> bool {
        let Some(preview) = self.preview.as_mut() else {
            return false;
        };
        preview.engaged = true;
        preview.searching = true;
        preview.selected = 0;
        true
    }

    pub(crate) fn stop_search(&mut self) -> bool {
        let Some(preview) = self.preview.as_mut() else {
            return false;
        };
        if !preview.searching {
            return false;
        }
        preview.searching = false;
        true
    }

    pub(crate) fn reset_selection(&mut self) {
        if let Some(preview) = self.preview.as_mut() {
            preview.engaged = true;
            preview.selected = 0;
        }
    }

    pub(crate) fn is_searching(&self) -> bool {
        self.preview.is_some_and(|preview| preview.searching)
    }

    pub(crate) fn destination(&self) -> Option<WindowId> {
        self.preview
            .map(|preview| preview.destination)
            .or_else(|| self.pending.map(|pending| pending.destination))
    }

    pub(crate) fn profile(&self) -> Option<ProfileId> {
        self.preview.map(|preview| preview.profile)
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn is_visible(&self) -> bool {
        self.preview.is_some()
    }

    pub(crate) fn confirm(
        &mut self,
        foreground: Option<WindowId>,
        destination_exists: bool,
    ) -> Option<Action> {
        let preview = self.preview.take()?;
        if foreground == Some(preview.destination) && destination_exists {
            Some(Action::Confirm {
                destination: preview.destination,
                profile: preview.profile,
                selected: preview.selected,
            })
        } else {
            Some(Action::Hide)
        }
    }

    pub(crate) fn cancel(&mut self) -> Option<Action> {
        self.pending = None;
        self.left_control = false;
        self.right_control = false;
        self.right_alt = false;
        self.preview.take().map(|_| Action::Hide)
    }

    fn control_down(&self) -> bool {
        self.left_control || self.right_control
    }

    fn set_control(&mut self, key: Key, down: bool) {
        match key {
            Key::LeftControl => self.left_control = down,
            Key::RightControl => self.right_control = down,
            _ => {}
        }
    }

    fn cancel_pending(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: Duration = Duration::ZERO;
    const T300: Duration = Duration::from_millis(300);
    const A: WindowId = WindowId(1);
    const B: WindowId = WindowId(2);

    #[test]
    fn monitor_lifecycle_is_idempotent_and_exit_is_terminal() {
        let mut state = MonitorState::default();
        assert_eq!(state, MonitorState::Paused);
        assert!(!state.pause());
        assert!(state.resume());
        assert_eq!(state, MonitorState::Running);
        assert!(!state.resume());
        assert!(state.pause());
        assert_eq!(state, MonitorState::Paused);
        state.exit();
        assert_eq!(state, MonitorState::Exited);
        assert!(!state.pause());
        assert!(!state.resume());
    }

    #[test]
    fn delivery_requires_original_foreground_window_and_released_ctrl() {
        assert!(delivery_is_ready(A, Some(A), true, false));
        assert!(!delivery_is_ready(A, Some(B), true, false));
        assert!(!delivery_is_ready(A, Some(A), false, false));
        assert!(!delivery_is_ready(A, Some(A), true, true));
        assert!(!delivery_is_ready(A, None, true, false));
    }

    #[test]
    fn custom_preview_delay_is_honoured_by_the_hold_timer() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer_with_delay(
                Duration::from_millis(400),
                Some(A),
                true,
                ProfileId::Generic,
                Duration::from_millis(500),
            ),
            None
        );
        assert_eq!(
            session.timer_with_delay(
                Duration::from_millis(500),
                Some(A),
                true,
                ProfileId::Generic,
                Duration::from_millis(500),
            ),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Generic
            })
        );
    }

    #[test]
    fn quick_ctrl_tap_never_shows_even_if_timer_arrives_late() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(session.key_up(Key::LeftControl), None);
        assert_eq!(session.timer(T300, Some(A), true, ProfileId::Generic), None);
    }

    #[test]
    fn ctrl_chord_cancels_preview_and_keeps_ctrl_available_to_the_app() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        let _ = session.key_down(Key::Other, Duration::from_millis(40), Some(A));
        assert_eq!(session.timer(T300, Some(A), true, ProfileId::Generic), None);
    }

    #[test]
    fn two_ctrl_keys_form_one_hold_until_both_are_released() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        let _ = session.key_down(Key::RightControl, Duration::from_millis(20), Some(A));
        session.key_up(Key::LeftControl);
        assert_eq!(
            session.timer(T300, Some(A), true, ProfileId::Generic),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Generic
            })
        );
        assert_eq!(session.key_up(Key::RightControl), Some(Action::Hide));
    }

    #[test]
    fn altgr_does_not_open_preview() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        let _ = session.key_down(Key::RightAlt, Duration::from_millis(10), Some(A));
        assert_eq!(session.timer(T300, Some(A), true, ProfileId::Generic), None);
    }

    #[test]
    fn ctrl_release_hides_unengaged_preview_but_navigation_pins_it() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer(T300, Some(A), true, ProfileId::Generic),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Generic
            })
        );
        assert_eq!(session.key_up(Key::LeftControl), Some(Action::Hide));

        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer(T300, Some(A), true, ProfileId::Generic),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Generic
            })
        );
        assert_eq!(session.set_selected(1, 5), Some(1));
        assert_eq!(session.key_up(Key::LeftControl), None);
        assert_eq!(
            session.confirm(Some(A), true),
            Some(Action::Confirm {
                destination: A,
                profile: ProfileId::Generic,
                selected: 1
            })
        );
        assert_eq!(session.confirm(Some(A), true), None);
    }

    #[test]
    fn search_pins_the_preview_and_keeps_its_original_destination_and_profile() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer(T300, Some(A), true, ProfileId::Chrome),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Chrome
            })
        );
        assert_eq!(session.set_selected(2, 5), Some(2));
        assert!(session.start_search());
        assert!(session.is_searching());
        assert_eq!(session.key_up(Key::LeftControl), None);
        assert!(session.is_visible());
        assert_eq!(session.destination(), Some(A));
        assert_eq!(session.profile(), Some(ProfileId::Chrome));
        assert_eq!(
            session.confirm(Some(A), true),
            Some(Action::Confirm {
                destination: A,
                profile: ProfileId::Chrome,
                selected: 0
            })
        );
    }

    #[test]
    fn stopping_search_keeps_the_engaged_preview_open_for_escape_or_confirmation() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        let _ = session.timer(T300, Some(A), true, ProfileId::Chrome);
        assert!(session.start_search());

        assert!(session.stop_search());
        assert!(!session.is_searching());
        assert!(session.is_visible());
        assert_eq!(session.key_up(Key::LeftControl), None);
        assert!(session.is_visible());
        assert_eq!(
            session.confirm(Some(A), true),
            Some(Action::Confirm {
                destination: A,
                profile: ProfileId::Chrome,
                selected: 0
            })
        );
    }

    #[test]
    fn pausing_cancels_pending_and_visible_sessions() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert!(session.has_pending());
        assert_eq!(session.cancel(), None);
        assert!(!session.has_pending());

        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer(T300, Some(A), true, ProfileId::Generic),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Generic
            })
        );
        assert_eq!(session.cancel(), Some(Action::Hide));
        assert!(!session.is_visible());
        assert_eq!(session.confirm(Some(A), true), None);
    }

    #[test]
    fn destroyed_destination_before_timeout_never_shows() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer(T300, Some(A), false, ProfileId::Generic),
            None
        );
    }

    #[test]
    fn ctrl_chord_after_preview_closes_it_and_never_confirms() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer(T300, Some(A), true, ProfileId::Generic),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Generic
            })
        );
        assert_eq!(
            session.key_down(Key::Other, T300, Some(A)),
            Some(Action::Hide)
        );
        assert_eq!(session.confirm(Some(A), true), None);
    }

    #[test]
    fn navigation_clamps_and_confirmation_returns_the_selected_item() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer(T300, Some(A), true, ProfileId::Chrome),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Chrome
            })
        );
        assert_eq!(session.profile(), Some(ProfileId::Chrome));
        assert_eq!(session.set_selected(0, 5), Some(0));
        assert_eq!(session.set_selected(1, 5), Some(1));
        assert_eq!(session.set_selected(2, 5), Some(2));
        assert_eq!(session.set_selected(3, 5), Some(3));
        assert_eq!(session.set_selected(4, 5), Some(4));
        assert_eq!(session.set_selected(5, 5), Some(4));
        assert_eq!(
            session.confirm(Some(A), true),
            Some(Action::Confirm {
                destination: A,
                profile: ProfileId::Chrome,
                selected: 4
            })
        );
    }

    #[test]
    fn selecting_after_catalog_reorder_keeps_the_session_pinned_and_clamps() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        let _ = session.timer(T300, Some(A), true, ProfileId::Chrome);

        assert_eq!(session.selected(), Some(0));
        assert_eq!(session.set_selected(3, 5), Some(3));
        assert_eq!(session.selected(), Some(3));
        assert_eq!(session.key_up(Key::LeftControl), None);
        assert!(session.is_visible());

        assert_eq!(session.set_selected(8, 2), Some(1));
        assert_eq!(session.set_selected(0, 0), None);
        assert_eq!(session.selected(), Some(0));
    }

    #[test]
    fn focus_change_or_destroyed_destination_cancels_pending_and_visible_sessions() {
        let mut session = Session::default();
        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(session.foreground_changed(Some(B), true), None);
        assert_eq!(session.timer(T300, Some(B), true, ProfileId::Generic), None);
        session.key_up(Key::LeftControl);

        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer(T300, Some(A), true, ProfileId::Chrome),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Chrome
            })
        );
        assert_eq!(
            session.foreground_changed(Some(B), true),
            Some(Action::Hide)
        );
        assert_eq!(session.profile(), None);
        assert_eq!(session.confirm(Some(A), true), None);
        session.key_up(Key::LeftControl);

        let _ = session.key_down(Key::LeftControl, T0, Some(A));
        assert_eq!(
            session.timer(T300, Some(A), true, ProfileId::Generic),
            Some(Action::Show {
                destination: A,
                profile: ProfileId::Generic
            })
        );
        assert_eq!(session.confirm(Some(A), false), Some(Action::Hide));
    }
}
