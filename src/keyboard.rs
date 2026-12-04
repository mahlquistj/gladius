//! Keyboard layout abstraction for technique (fingering) grading
//!
//! This module defines *how a layout expresses a shift rule*, not the rules
//! themselves. **The crate intentionally ships no real layouts** — layout
//! data is owned by the host, which knows its physical keyboard, language,
//! and custom (QMK-style) mappings. The library consumes exactly one
//! resolved [`KeyboardLayout`] and asks it for a [`ShiftRule`] per character.
//!
//! See `docs/fingering-plan.md` §3 for the rationale.
//!
//! # Modeling
//!
//! A [`KeyboardLayout::shift_rule`] is a *total* function returning one of
//! three outcomes — this is why it returns [`ShiftRule`] rather than an
//! `Option`:
//!
//! * [`ShiftRule::Graded`] - the layout has an opinion; the typed
//!   shift must be a member of the contained [`AllowedShift`] set
//! * [`ShiftRule::Ignored`] - not gradeable (e.g. symbols the layout doesn't
//!   want to judge); excluded from the technique metric, **not** a free
//!   `Correct`
//!
//! A lookup miss (no entry for a character) is [`ShiftRule::Ignored`].

use crate::{FingeringVerdict, ShiftEvidence};

/// Which shift states are acceptable for a given character
///
/// A bitset over the three *recorded* shift states that a [`Keystroke`] can
/// carry (see [`ShiftEvidence`]): no shift, left shift, right shift. A typed
/// keystroke is technique-`Correct` iff its recorded state is a member of the
/// set.
///
/// The three members map to evidence as:
///
/// * [`ShiftEvidence::NonePressed`] ↔ the `NO_SHIFT` bit
/// * [`ShiftEvidence::Pressed(ShiftKey::Left)`] ↔ the `LEFT` bit
/// * [`ShiftEvidence::Pressed(ShiftKey::Right)`] ↔ the `RIGHT` bit
///
/// [`Keystroke`]: crate::Keystroke
/// [`ShiftEvidence`]: crate::ShiftEvidence
/// [`ShiftEvidence::NonePressed`]: crate::ShiftEvidence::NonePressed
/// [`ShiftEvidence::Pressed(ShiftKey::Left)`]: crate::ShiftEvidence::Pressed
/// [`ShiftEvidence::Pressed(ShiftKey::Right)`]: crate::ShiftEvidence::Pressed
/// [`ShiftKey::Left`]: crate::ShiftKey::Left
/// [`ShiftKey::Right`]: crate::ShiftKey::Right
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct AllowedShift(u8);

impl AllowedShift {
    /// No shift key pressed is acceptable
    pub const NO_SHIFT: u8 = 1 << 0;
    /// Left shift is acceptable
    pub const LEFT: u8 = 1 << 1;
    /// Right shift is acceptable
    pub const RIGHT: u8 = 1 << 2;

    /// Construct from a raw bitset (only the low three bits are used)
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits & (Self::NO_SHIFT | Self::LEFT | Self::RIGHT))
    }

    /// The empty set (nothing allowed — never produced by grading logic,
    /// but a valid intermediate)
    pub const NONE: AllowedShift = Self(0);

    /// Only unshifted typing is allowed (`{no shift}`) — lowercase letters
    pub const ONLY_NONE: AllowedShift = Self(Self::NO_SHIFT);

    /// Only the left shift is allowed (`{left}`)
    pub const ONLY_LEFT: AllowedShift = Self(Self::LEFT);

    /// Only the right shift is allowed (`{right}`)
    pub const ONLY_RIGHT: AllowedShift = Self(Self::RIGHT);

    /// Either shift is allowed, but not the unshifted state (`{left, right}`)
    pub const EITHER_SHIFT: AllowedShift = Self(Self::LEFT | Self::RIGHT);

    /// All three recorded states are allowed
    pub const ANY: AllowedShift = Self(Self::NO_SHIFT | Self::LEFT | Self::RIGHT);

    /// Whether `state` (a [`ShiftEvidence`] mapped to its bit) is a member
    ///
    /// Returns `false` for [`ShiftEvidence::NotRecorded`]; callers must check
    /// for `NotRecorded` *before* consulting membership — that case means
    /// "no evidence" and is not graded at all, not "graded as wrong".
    ///
    /// [`ShiftEvidence`]: crate::ShiftEvidence
    /// [`ShiftEvidence::NotRecorded`]: crate::ShiftEvidence::NotRecorded
    pub const fn contains(&self, evidence: crate::ShiftEvidence) -> bool {
        use crate::ShiftEvidence as E;
        let bit = match evidence {
            E::NotRecorded => return false,
            E::NonePressed => Self::NO_SHIFT,
            E::Pressed(crate::ShiftKey::Left) => Self::LEFT,
            E::Pressed(crate::ShiftKey::Right) => Self::RIGHT,
        };
        self.0 & bit != 0
    }

    /// Union of two sets
    pub const fn union(self, other: AllowedShift) -> AllowedShift {
        Self(self.0 | other.0)
    }

    /// The raw bitset (low three bits)
    pub const fn bits(&self) -> u8 {
        self.0
    }
}

/// Whether a character is shift-graded by a layout, and how
///
/// The two-variant design (rather than `Option<AllowedShift>`) keeps the
/// "not gradeable" case explicit: [`ShiftRule::Ignored`] means *excluded from
/// the metric*, which is semantically different from a grading that happens
/// to pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftRule {
    /// The layout has an opinion: the typed shift must be in this set
    Graded(AllowedShift),
    /// Not gradeable — excluded from the technique metric (verdict `None`)
    Ignored,
}

/// A source of per-character shift rules
///
/// Implement this on a host-owned table (a `HashMap<char, ShiftRule>`, a
/// static array, a QMK layer, ...). The library never provides a concrete
/// implementation — see the module docs.
///
/// # Contract
///
/// * Total: every `char` maps to some [`ShiftRule`].
/// * A character with no intended rule returns [`ShiftRule::Ignored`].
/// * Implementations must NOT consult [`ShiftEvidence::NotRecorded`]; grading
///   is skipped upstream before a layout is consulted.
///
/// [`ShiftEvidence::NotRecorded`]: crate::ShiftEvidence::NotRecorded
///
/// `Debug` is a supertrait so sessions holding `Rc<dyn KeyboardLayout>`
/// keep their derived `Debug`.
pub trait KeyboardLayout: std::fmt::Debug {
    /// The shift rule for a character
    fn shift_rule(&self, ch: char) -> ShiftRule;
}

/// A resolved grading context for a single keystroke
///
/// Bundles the layout borrow with grading policy so `InputHandler` doesn't
/// need to know where the layout lives (the session owns it; see plan §4
/// Option 1). Constructed per call on the hot path — it is a plain two-field
/// struct, no allocation.
#[derive(Debug)]
pub struct Grading<'a> {
    /// The host-provided layout consulted per character
    ///
    /// `Debug` bound comes from the [`KeyboardLayout`] supertrait.
    pub layout: &'a dyn KeyboardLayout,
    /// Whether typing an uppercase char with no shift (`NonePressed`) is
    /// graded `Correct` (Caps Lock adopted) instead of `Wrong`
    pub allow_capslock: bool,
}

impl Grading<'_> {
    /// Grade the technique of a correctly-typed character
    ///
    /// Returns `None` exactly when the keystroke is *not gradeable*:
    /// no evidence (`NotRecorded`) or the layout is `Ignored` for this char.
    /// `Some(_)` always means a real grade happened.
    ///
    /// This is pure set membership (plan §2): verdict = recorded shift state
    /// ∈ allowed set, with `allow_capslock` widening the set by `NO_SHIFT`
    /// rather than suppressing the grade ("config defines correct technique").
    pub fn verdict(
        &self,
        expected: char,
        evidence: crate::ShiftEvidence,
    ) -> Option<FingeringVerdict> {
        // Silence is not a grade — absence of evidence exits before the
        // layout is consulted at all.
        if evidence == ShiftEvidence::NotRecorded {
            return None;
        }
        match self.layout.shift_rule(expected) {
            ShiftRule::Ignored => None,
            ShiftRule::Graded(allowed) => {
                let allowed = if self.allow_capslock {
                    // Caps Lock allowed == Caps Lock *is* correct technique:
                    // no-shift joins the allowed set, verdict is still graded.
                    allowed.union(AllowedShift::ONLY_NONE)
                } else {
                    allowed
                };
                Some(if allowed.contains(evidence) {
                    FingeringVerdict::Correct
                } else {
                    FingeringVerdict::Wrong
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ShiftEvidence, ShiftKey};

    /// A tiny fixture layout — **test data only**, not a shipped layout.
    ///
    /// Mirrors the reference rules the docs suggest hosts ship for US QWERTY
    /// touch-typing: lowercase letters allow only no-shift; uppercase letters
    /// are graded per a small opposite-hand table; everything else is ignored.
    #[derive(Debug)]
    struct FixtureLayout;

    impl FixtureLayout {
        /// Opposite-hand shift side for an uppercase letter (illustrative,
        /// partial — only enough to exercise both branches in tests).
        ///
        /// Left-hand letters (QWERTY `Q R T A S D F Z X C V B`) grade to
        /// right shift; a couple of right-hand letters grade to left shift.
        fn upper_side(ch: char) -> AllowedShift {
            match ch {
                'Q' | 'R' | 'T' | 'A' | 'S' | 'D' | 'F' | 'Z' | 'X' | 'C' | 'V' | 'B' => {
                    AllowedShift::ONLY_RIGHT
                }
                _ => AllowedShift::ONLY_LEFT,
            }
        }
    }

    impl KeyboardLayout for FixtureLayout {
        fn shift_rule(&self, ch: char) -> ShiftRule {
            if ch.is_ascii_lowercase() {
                ShiftRule::Graded(AllowedShift::ONLY_NONE)
            } else if ch.is_ascii_uppercase() {
                ShiftRule::Graded(Self::upper_side(ch))
            } else {
                // digits, symbols, space, punctuation: not graded
                ShiftRule::Ignored
            }
        }
    }

    #[test]
    fn allowed_shift_membership() {
        let only_none = AllowedShift::ONLY_NONE;
        assert!(only_none.contains(ShiftEvidence::NonePressed));
        assert!(!only_none.contains(ShiftEvidence::Pressed(ShiftKey::Left)));
        assert!(!only_none.contains(ShiftEvidence::Pressed(ShiftKey::Right)));
        // NotRecorded is never a member (graded upstream, not here)
        assert!(!only_none.contains(ShiftEvidence::NotRecorded));

        let right = AllowedShift::ONLY_RIGHT;
        assert!(right.contains(ShiftEvidence::Pressed(ShiftKey::Right)));
        assert!(!right.contains(ShiftEvidence::Pressed(ShiftKey::Left)));
        assert!(!right.contains(ShiftEvidence::NonePressed));

        let either = AllowedShift::EITHER_SHIFT;
        assert!(either.contains(ShiftEvidence::Pressed(ShiftKey::Left)));
        assert!(either.contains(ShiftEvidence::Pressed(ShiftKey::Right)));
        assert!(!either.contains(ShiftEvidence::NonePressed));

        let any = AllowedShift::ANY;
        assert!(any.contains(ShiftEvidence::NonePressed));
        assert!(any.contains(ShiftEvidence::Pressed(ShiftKey::Left)));
        assert!(any.contains(ShiftEvidence::Pressed(ShiftKey::Right)));
    }

    #[test]
    fn allowed_shift_union_and_bits() {
        let merged = AllowedShift::ONLY_LEFT.union(AllowedShift::ONLY_RIGHT);
        assert_eq!(merged, AllowedShift::EITHER_SHIFT);
        assert_eq!(merged.bits(), AllowedShift::LEFT | AllowedShift::RIGHT);

        // from_bits masks to the low three bits
        assert_eq!(AllowedShift::from_bits(0xFF), AllowedShift::ANY);
        assert_eq!(AllowedShift::NONE.bits(), 0);
    }

    #[test]
    fn fixture_lowercase() {
        let layout = FixtureLayout;
        let rule = layout.shift_rule('y');
        assert_eq!(rule, ShiftRule::Graded(AllowedShift::ONLY_NONE));
        if let ShiftRule::Graded(allowed) = rule {
            assert!(allowed.contains(ShiftEvidence::NonePressed));
            assert!(!allowed.contains(ShiftEvidence::Pressed(ShiftKey::Left)));
        }
    }

    #[test]
    fn fixture_uppercase_opposite_hand() {
        let layout = FixtureLayout;
        // 'A' is a left-hand letter -> right shift allowed
        match layout.shift_rule('A') {
            ShiftRule::Graded(allowed) => {
                assert!(allowed.contains(ShiftEvidence::Pressed(ShiftKey::Right)));
                assert!(!allowed.contains(ShiftEvidence::Pressed(ShiftKey::Left)));
                assert!(!allowed.contains(ShiftEvidence::NonePressed));
            }
            ShiftRule::Ignored => panic!("A should be graded"),
        }
    }

    #[test]
    fn fixture_symbols_ignored() {
        let layout = FixtureLayout;
        assert_eq!(layout.shift_rule('3'), ShiftRule::Ignored);
        assert_eq!(layout.shift_rule('@'), ShiftRule::Ignored);
        assert_eq!(layout.shift_rule(' '), ShiftRule::Ignored);
        // lookup "miss" for an out-of-alphabet char
        assert_eq!(layout.shift_rule('あ'), ShiftRule::Ignored);
    }
}
