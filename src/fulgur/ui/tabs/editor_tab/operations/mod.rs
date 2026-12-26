mod baseline;
mod persistence;
mod settings_language;
mod text_replacement;
mod whitespace;

pub use text_replacement::{
    replace_editor_range, replace_editor_text, replace_editor_text_undoable,
};
pub use whitespace::WhitespaceCleanup;
