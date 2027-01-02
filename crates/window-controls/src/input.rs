//! Keyboard and pointer input shared by drawn controls.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Tab,
    Enter,
    Space,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F4,
    /// A letter or digit, upper case.
    Char(char),
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// The turns of the mouse wheel not yet used: a precision touchpad sends a
/// notch in small parts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Wheel {
    part: i32,
}
impl Wheel {
    /// One notch, `WHEEL_DELTA`.
    pub const NOTCH: i32 = 120;

    /// Take one message's `delta`, positive away from the user, and return the
    /// steps to move: negative for earlier ones, as turning away is. What is
    /// left of a step is kept, until the wheel turns the other way. For more
    /// than one step a notch, pass `delta` times their number.
    pub fn turn(&mut self, delta: i32) -> i32 {
        if delta.signum() == -self.part.signum() {
            self.part = 0;
        }
        let total = self.part.saturating_add(delta);
        self.part = total % Self::NOTCH;
        -(total / Self::NOTCH)
    }
}
