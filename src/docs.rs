use std::{collections::HashMap, sync::LazyLock};

use serde::Deserialize;

#[derive(Deserialize)]
pub struct QtComponentDocs {
    pub description: String,
    pub members: HashMap<String, String>,
}

pub static QT_DOCS: LazyLock<HashMap<String, QtComponentDocs>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/qt_docs.json")).unwrap_or_default()
});
