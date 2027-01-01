//! The page: an editor whose document is the file's own text.
//!
//! Nothing here turns Markdown into something else and back. The buffer
//! holds the file's bytes, and what is drawn is worked out from them, so a
//! file that is opened and saved is the same file.
//!
//! - `script`, `breaks`, `words`: rules for mixed Chinese and Latin text.
//! - `compare`: what is different between two versions.
//! - `line`: one line, shaped and wrapped.
//! - `page`: what each line is and how tall.
//! - `pictures`: reading the pictures of a piece.
//! - `search`: finding words, and putting others in their place.
//! - `editor`: the selection, editing and scrolling.
//! - `input`: input methods.
//! - `element`: drawing, and the mouse.

mod breaks;
mod compare;
mod editor;
mod element;
mod input;
mod line;
mod page;
mod pictures;
mod script;
mod search;
mod style;
#[cfg(test)]
mod tests;
mod words;

pub use compare::Comparison;
pub use editor::{Editor, EditorEvent, actions, key_bindings};
pub use pictures::NewPicture;
pub use style::{Colors, Fonts, LineKind, PageStyle};
