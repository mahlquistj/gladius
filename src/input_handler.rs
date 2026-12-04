//! # Input Handler Module - Keystroke Processing and Validation
//!
//! This module provides the core input processing logic for typing trainers.
//! It handles character validation, input state management, and coordinates
//! between user input and the text buffer to determine typing correctness.
//!
//! ## Key Responsibilities
//!
//! - **Input Validation**: Compare typed characters against expected text
//! - **State Management**: Track current typing position and input history
//! - **Result Classification**: Categorize each keystroke as correct, wrong, corrected, or deleted
//! - **Buffer Coordination**: Update text buffer states based on typing results
//!
//! ## Input Processing Flow
//!
#![doc = simple_mermaid::mermaid!("../diagrams/input_handler_flow.mmd")]
//!
//! ## Usage Example
//!
//! ```rust
//! use gladius::input_handler::InputHandler;
//! use gladius::buffer::Buffer;
//! use gladius::Keystroke;
//!
//! let mut handler = InputHandler::new();
//! let mut buffer = Buffer::new("hello").unwrap();
//!
//! // Process correct input (no layout ⇒ not technique-graded)
//! if let Some((char, result)) = handler.process_input(Keystroke::from(Some('h')), &mut buffer, None) {
//!     println!("Typed '{}' with result: {:?}", char, result);
//! }
//! ```

use crate::buffer::Buffer;
use crate::keyboard::Grading;
use crate::{CharacterResult, Keystroke, State};

/// Core input processor for typing validation and state management
///
/// Maintains the current typing state and processes each keystroke to determine
/// correctness. Coordinates with the text buffer to update character and word
/// states based on typing results.
///
/// # State Management
///
/// The input handler tracks:
/// - Current input position in the text
/// - History of all typed characters
/// - Validation results for each keystroke
///
/// # Performance
///
/// - Input processing: O(1) per keystroke
/// - Position tracking: O(1) lookups
/// - Memory usage: O(n) where n is input length
#[derive(Debug, Clone)]
pub struct InputHandler {
    /// All characters typed so far in the current session
    input: Vec<char>,
}

impl InputHandler {
    /// Create a new input handler for a typing session
    pub fn new() -> Self {
        Self { input: vec![] }
    }

    /// Check if no characters have been typed yet
    pub fn is_input_empty(&self) -> bool {
        self.input.is_empty()
    }

    /// Get the number of characters typed so far
    pub fn input_len(&self) -> usize {
        self.input.len()
    }

    /// Check if the entire text has been successfully typed
    pub fn is_fully_typed(&self, text_len: usize) -> bool {
        self.input.len() == text_len
    }

    /// Process a keystroke and return the character and its validation result
    ///
    /// This is the main entry point for input processing. Handles both character
    /// input and deletions, updating the input state and text buffer accordingly.
    ///
    /// # Parameters
    ///
    /// * `keystroke` - The typed character (with optional shift evidence) or
    ///   a deletion
    /// * `text_buffer` - Mutable reference to the text buffer for state updates
    /// * `grading` - Optional grading context; `None` (no layout configured)
    ///   means technique is never graded — every verdict is `None`
    ///
    /// # Returns
    ///
    /// `Some((character, result))` if input was processed, `None` if text is complete
    /// or no valid input was provided.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use gladius::input_handler::InputHandler;
    /// use gladius::buffer::Buffer;
    /// use gladius::{CharacterResult, Keystroke};
    ///
    /// let mut handler = InputHandler::new();
    /// let mut buffer = Buffer::new("hello").unwrap();
    ///
    /// // Type correct character (no grading: verdict is None)
    /// if let Some((ch, result)) = handler.process_input(Keystroke::from(Some('h')), &mut buffer, None) {
    ///     assert_eq!(ch, 'h');
    ///     assert_eq!(result, CharacterResult::Correct(None));
    /// }
    /// ```
    pub fn process_input(
        &mut self,
        keystroke: impl Into<Keystroke>,
        text_buffer: &mut Buffer,
        grading: Option<&Grading>,
    ) -> Option<(char, CharacterResult)> {
        if self.is_fully_typed(text_buffer.text_len()) {
            return None;
        }

        let keystroke = keystroke.into();

        keystroke
            .char
            .and_then(|char| {
                self.add_input(char, keystroke.shift, grading, text_buffer)
                    .map(|result| (char, result))
            })
            .or_else(|| self.delete_input(text_buffer))
    }

    /// Add character to input
    fn add_input(
        &mut self,
        input: char,
        shift: crate::ShiftEvidence,
        grading: Option<&Grading>,
        text_buffer: &mut Buffer,
    ) -> Option<CharacterResult> {
        let index = self.input.len();
        let character = text_buffer.get_character_mut(index)?;

        let result;
        let new_state;
        let prev_state = character.state;

        if character.char != input {
            new_state = State::Wrong;
            result = CharacterResult::Wrong;
        } else {
            // Technique verdict for a correctly typed character; `None` when
            // there is no layout, no evidence, or the layout ignores this char.
            let verdict = grading.and_then(|g| g.verdict(character.char, shift));
            result = match prev_state {
                State::None => {
                    new_state = State::Correct(verdict);
                    CharacterResult::Correct(verdict)
                }
                State::WasWrong => {
                    new_state = State::Corrected(verdict);
                    CharacterResult::Corrected(verdict)
                }
                State::WasCorrected => {
                    new_state = State::Corrected(verdict);
                    // This is not a mistake - The result of the input was that it was correctly
                    // typed because it was corrected before. But the state of the character should
                    // only be Corrected, as it once was Wrong.
                    CharacterResult::Correct(verdict)
                }
                State::WasCorrect => {
                    new_state = State::Correct(verdict);
                    CharacterResult::Correct(verdict)
                }
                // The input was already typed - That shouldn't happen
                _ => unreachable!("Tried to add to already typed character!"),
            }
        }

        // Push input
        self.input.push(input);

        // Update the character itself
        character.state = new_state;

        // Update word state
        text_buffer.update_word_state_incrementally(index, new_state);

        Some(result)
    }

    /// Delete character from input
    fn delete_input(&mut self, text_buffer: &mut Buffer) -> Option<(char, CharacterResult)> {
        // Delete the char from the input
        let deleted = self.input.pop()?;

        let index = self.input.len();

        // Safety: No matter when the current function is called, because of the pop above
        // the input length should always be under or equal to the length of characters.
        let character = text_buffer
            .get_character_mut(index)
            .expect("Failed to get current character");

        let prev_state = character.state;

        // Update character
        match prev_state {
            State::Wrong => character.state = State::WasWrong,
            State::Corrected(_) => character.state = State::WasCorrected,
            State::Correct(_) => character.state = State::WasCorrect,
            // The input was not already typed - That shouldn't happen
            _ => unreachable!("Tried to delete a non-typed character!"),
        }

        let result = CharacterResult::Deleted(prev_state);

        let character_state = character.state;
        // Update word state
        text_buffer.update_word_state_incrementally(index, character_state);

        Some((deleted, result))
    }
}

impl Default for InputHandler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::keyboard::{AllowedShift, Grading, KeyboardLayout, ShiftRule};
    use crate::{FingeringVerdict, Keystroke, ShiftEvidence, ShiftKey};

    /// Minimal host-style layout, per the plan's examples:
    /// `y` (lower) allows only no-shift; `Y` allows only RIGHT shift
    /// (user's original example); digits are not graded.
    #[derive(Debug)]
    struct TestLayout;

    impl KeyboardLayout for TestLayout {
        fn shift_rule(&self, ch: char) -> ShiftRule {
            match ch {
                'y' => ShiftRule::Graded(AllowedShift::ONLY_NONE),
                'Y' => ShiftRule::Graded(AllowedShift::ONLY_RIGHT),
                _ => ShiftRule::Ignored,
            }
        }
    }

    fn graded(allow_capslock: bool) -> Grading<'static> {
        Grading {
            layout: &TestLayout,
            allow_capslock,
        }
    }

    #[test]
    fn test_transition_table_expected_char() {
        // §6 rows: prev State None, typing the expected char
        let g = graded(false);
        let mut buffer = Buffer::new("yY").unwrap();
        let mut handler = InputHandler::new();

        // None + lowercase y, no shift (correct finger) → Correct(Some(Correct))
        let (_, result) = handler
            .process_input(
                Keystroke::with_evidence('y', ShiftEvidence::NonePressed),
                &mut buffer,
                Some(&g),
            )
            .unwrap();
        assert_eq!(
            result,
            CharacterResult::Correct(Some(FingeringVerdict::Correct))
        );
        assert_eq!(
            buffer.get_character(0).unwrap().state,
            State::Correct(Some(FingeringVerdict::Correct))
        );

        // None + uppercase Y with LEFT shift (wrong finger) → Correct(Some(Wrong))
        let (_, result) = handler
            .process_input(
                Keystroke::with_evidence('Y', ShiftEvidence::Pressed(ShiftKey::Left)),
                &mut buffer,
                Some(&g),
            )
            .unwrap();
        assert_eq!(
            result,
            CharacterResult::Correct(Some(FingeringVerdict::Wrong))
        );
        assert_eq!(
            buffer.get_character(1).unwrap().state,
            State::Correct(Some(FingeringVerdict::Wrong))
        );
    }

    #[test]
    fn test_transition_table_no_evidence_and_ignored() {
        let g = graded(false);
        let mut buffer = Buffer::new("y1").unwrap();
        let mut handler = InputHandler::new();

        // No evidence (legacy path) → verdict None, never graded
        let (_, result) = handler
            .process_input(Some('y'), &mut buffer, Some(&g))
            .unwrap();
        assert_eq!(result, CharacterResult::Correct(None));

        // Evidence present but layout Ignored (digit) → verdict None
        let (_, result) = handler
            .process_input(
                Keystroke::with_evidence('1', ShiftEvidence::NonePressed),
                &mut buffer,
                Some(&g),
            )
            .unwrap();
        assert_eq!(result, CharacterResult::Correct(None));
    }

    #[test]
    fn test_transition_table_correction_paths() {
        let g = graded(false);
        // Two chars so a wrong first keystroke doesn't fill the buffer
        let mut buffer = Buffer::new("y ").unwrap();
        let mut handler = InputHandler::new();

        // Wrong char → Wrong (fingering moot)
        handler
            .process_input(
                Keystroke::with_evidence('x', ShiftEvidence::NonePressed),
                &mut buffer,
                Some(&g),
            )
            .unwrap();

        // Delete → Deleted(Wrong), state WasWrong (Was* carries no verdict, §5)
        let (_, result) = handler
            .process_input(Keystroke::delete(), &mut buffer, Some(&g))
            .unwrap();
        assert_eq!(result, CharacterResult::Deleted(State::Wrong));
        assert_eq!(buffer.get_character(0).unwrap().state, State::WasWrong);

        // Retype with wrong finger → Corrected(Some(Wrong)) (§6 row 4)
        let (_, result) = handler
            .process_input(
                Keystroke::with_evidence('y', ShiftEvidence::Pressed(ShiftKey::Left)),
                &mut buffer,
                Some(&g),
            )
            .unwrap();
        assert_eq!(
            result,
            CharacterResult::Corrected(Some(FingeringVerdict::Wrong))
        );
        assert_eq!(
            buffer.get_character(0).unwrap().state,
            State::Corrected(Some(FingeringVerdict::Wrong))
        );

        // Delete the corrected-but-misfingered char → WasCorrected
        // (§5: Was* carries no verdict; the verdict stays in history via
        // Deleted(prev_state))
        let (_, result) = handler
            .process_input(Keystroke::delete(), &mut buffer, Some(&g))
            .unwrap();
        assert_eq!(
            result,
            CharacterResult::Deleted(State::Corrected(Some(FingeringVerdict::Wrong)))
        );
        assert_eq!(buffer.get_character(0).unwrap().state, State::WasCorrected);
    }

    #[test]
    fn test_allow_capslock() {
        let mut buffer = Buffer::new("Y").unwrap();
        let mut handler = InputHandler::new();

        // Uppercase with recorded shift-absence:
        // allow_capslock=false → Wrong
        let (_, result) = handler
            .process_input(
                Keystroke::with_evidence('Y', ShiftEvidence::NonePressed),
                &mut buffer,
                Some(&graded(false)),
            )
            .unwrap();
        assert_eq!(
            result,
            CharacterResult::Correct(Some(FingeringVerdict::Wrong))
        );

        // allow_capslock=true → Correct (allowed == endorsed, §4)
        let mut buffer = Buffer::new("Y").unwrap();
        let mut handler = InputHandler::new();
        let (_, result) = handler
            .process_input(
                Keystroke::with_evidence('Y', ShiftEvidence::NonePressed),
                &mut buffer,
                Some(&graded(true)),
            )
            .unwrap();
        assert_eq!(
            result,
            CharacterResult::Correct(Some(FingeringVerdict::Correct))
        );
    }

    #[test]
    fn test_stray_shift_on_lowercase_is_wrong() {
        let mut buffer = Buffer::new("y").unwrap();
        let mut handler = InputHandler::new();

        // lowercase with ANY shift pressed → allowed set is {None} → Wrong
        let (_, result) = handler
            .process_input(
                Keystroke::with_evidence('y', ShiftEvidence::Pressed(ShiftKey::Right)),
                &mut buffer,
                Some(&graded(true)), // capslock flag must not rescue lowercase
            )
            .unwrap();
        assert_eq!(
            result,
            CharacterResult::Correct(Some(FingeringVerdict::Wrong))
        );
    }

    #[test]
    fn test_no_layout_never_grades() {
        // §3 off-by-absence: grading parameter None → all verdicts None,
        // even with full evidence
        let mut buffer = Buffer::new("Y").unwrap();
        let mut handler = InputHandler::new();
        let (_, result) = handler
            .process_input(
                Keystroke::with_evidence('Y', ShiftEvidence::Pressed(ShiftKey::Left)),
                &mut buffer,
                None,
            )
            .unwrap();
        assert_eq!(result, CharacterResult::Correct(None));
    }

    #[test]
    fn test_input_handler_basic() {
        let mut text_buffer = Buffer::new("abc").unwrap();
        let mut input_handler = InputHandler::new();

        // Type correct character
        let result = input_handler
            .process_input(Some('a'), &mut text_buffer, None)
            .unwrap();
        assert_eq!(result.0, 'a');
        assert!(matches!(result.1, CharacterResult::Correct(None)));
        assert_eq!(input_handler.input_len(), 1);
        assert!(!input_handler.is_input_empty());

        // Type wrong character
        let result = input_handler
            .process_input(Some('x'), &mut text_buffer, None)
            .unwrap();
        assert_eq!(result.0, 'x');
        assert!(matches!(result.1, CharacterResult::Wrong));
        assert_eq!(input_handler.input_len(), 2);

        // Delete 'x'
        let result = input_handler
            .process_input(None, &mut text_buffer, None)
            .unwrap();
        assert_eq!(result.0, 'x');
        assert!(matches!(result.1, CharacterResult::Deleted(_)));
        assert_eq!(input_handler.input_len(), 1);

        // Type correct 'b'
        let result = input_handler
            .process_input(Some('b'), &mut text_buffer, None)
            .unwrap();
        assert_eq!(result.0, 'b');
        assert!(matches!(result.1, CharacterResult::Corrected(None)));
        assert_eq!(input_handler.input_len(), 2);

        // Type correct 'c'
        let result = input_handler
            .process_input(Some('c'), &mut text_buffer, None)
            .unwrap();
        assert_eq!(result.0, 'c');
        assert!(matches!(result.1, CharacterResult::Correct(None)));
        assert_eq!(input_handler.input_len(), 3);

        // Should be fully typed
        assert!(input_handler.is_fully_typed(text_buffer.text_len()));

        // Should return None when trying to input more
        assert!(
            input_handler
                .process_input(Some('d'), &mut text_buffer, None)
                .is_none()
        );
    }

    #[test]
    fn test_input_handler_deletion() {
        let mut text_buffer = Buffer::new("abc").unwrap();
        let mut input_handler = InputHandler::new();

        // Can't delete from empty input
        assert!(
            input_handler
                .process_input(None, &mut text_buffer, None)
                .is_none()
        );

        // Type a character then delete it
        input_handler
            .process_input(Some('a'), &mut text_buffer, None)
            .unwrap();
        assert_eq!(input_handler.input_len(), 1);

        let result = input_handler
            .process_input(None, &mut text_buffer, None)
            .unwrap();
        assert_eq!(result.0, 'a');
        assert!(matches!(result.1, CharacterResult::Deleted(_)));
        assert_eq!(input_handler.input_len(), 0);
    }

    #[test]
    fn test_input_handler_correction_sequence() {
        let mut text_buffer = Buffer::new("abc").unwrap();
        let mut input_handler = InputHandler::new();

        // Type wrong, delete, type correct
        input_handler
            .process_input(Some('x'), &mut text_buffer, None)
            .unwrap(); // Wrong
        input_handler
            .process_input(None, &mut text_buffer, None)
            .unwrap(); // Delete
        let result = input_handler
            .process_input(Some('a'), &mut text_buffer, None)
            .unwrap(); // Correct

        assert_eq!(result.0, 'a');
        assert!(matches!(result.1, CharacterResult::Corrected(None)));
    }
}
