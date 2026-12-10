mod completion;
mod diagnostics;
mod document_symbol;
mod goto_definition;
mod highlight;
mod hover;
mod rename;
mod workspace_symbol;

pub use completion::completion;
pub use diagnostics::diagnostics;
pub use document_symbol::document_symbol;
pub use goto_definition::goto_definition;
pub use highlight::document_highlight;
pub use hover::hover;
pub use rename::{RegistrySync, prepare_rename, rename, will_rename_files};
pub use workspace_symbol::workspace_symbol;
