use std::{fmt, str::FromStr};

use tower_lsp::lsp_types::{Location, Position, Range};
use tree_sitter::Node;

pub mod extractors;

pub trait TypeNameResolver {
    fn resolve_type_name<'a>(&'a self, raw: &'a str) -> &'a str;
}

impl TypeNameResolver for () {
    fn resolve_type_name<'a>(&'a self, raw: &'a str) -> &'a str {
        raw
    }
}

pub trait QMLMember {
    fn name(&self) -> &str;
    fn format_signature(&self, resolver: &dyn TypeNameResolver) -> String;
}

#[derive(Clone)]
pub enum QMLTypeKind {
    /// The usual QML components
    Object { creatable: bool },
    /// QML value type (e.g. `int`, `string`, `font`, `color`)
    ValueType,
    /// C++ base types (`QObject`, `QQuickAnchors`, etc.)
    /// Resolvable via `prototype` chains
    Anonymous,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub enum QMLPropertyModifier {
    #[default]
    None,
    Readonly,
    Required,
    Default,
}

#[derive(Clone)]
pub struct QMLProperty {
    pub name: String,
    pub type_name: String,
    pub modifier: QMLPropertyModifier,
    pub range: Option<Range>,
}

#[derive(Clone)]
pub struct QMLParameter {
    pub name: String,
    pub type_name: Option<String>,
}

#[derive(Clone)]
pub struct QMLSignal {
    pub name: String,
    pub parameters: Vec<QMLParameter>,
    pub range: Option<Range>,
}

#[derive(Clone)]
pub struct QMLMethod {
    pub name: String,
    pub return_type: Option<String>,
    pub parameters: Vec<QMLParameter>,
    pub range: Option<Range>,
}

#[derive(Clone)]
pub struct QMLType {
    pub name: String,
    pub cpp_name: Option<String>,
    pub kind: QMLTypeKind,

    pub prototype: Option<String>,
    pub module: Option<String>,
    pub extension: Option<String>,

    pub properties: Vec<QMLProperty>,
    pub signals: Vec<QMLSignal>,
    pub methods: Vec<QMLMethod>,

    pub location: Option<Location>,
}

impl FromStr for QMLPropertyModifier {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "" => Ok(QMLPropertyModifier::None),
            "readonly" => Ok(QMLPropertyModifier::Readonly),
            "required" => Ok(QMLPropertyModifier::Required),
            "default" => Ok(QMLPropertyModifier::Default),
            _ => Err(()),
        }
    }
}

impl fmt::Display for QMLPropertyModifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let property_modifier_str = match self {
            QMLPropertyModifier::None => "",
            QMLPropertyModifier::Readonly => "readonly ",
            QMLPropertyModifier::Required => "required ",
            QMLPropertyModifier::Default => "default ",
        };
        write!(f, "{}", property_modifier_str)
    }
}

impl QMLMember for QMLProperty {
    fn name(&self) -> &str {
        &self.name
    }

    fn format_signature(&self, resolver: &dyn TypeNameResolver) -> String {
        format!(
            "{}property {}: {}",
            self.modifier,
            self.name,
            resolver.resolve_type_name(&self.type_name)
        )
    }
}

impl fmt::Display for QMLProperty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_signature(&()))
    }
}

impl QMLParameter {
    pub fn format_with(&self, resolver: &dyn TypeNameResolver) -> String {
        match &self.type_name {
            Some(type_name) => format!("{}: {}", self.name, resolver.resolve_type_name(type_name)),
            None => self.name.clone(),
        }
    }
}

impl fmt::Display for QMLParameter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_with(&()))
    }
}

impl QMLMember for QMLSignal {
    fn name(&self) -> &str {
        &self.name
    }

    fn format_signature(&self, resolver: &dyn TypeNameResolver) -> String {
        let params = self
            .parameters
            .iter()
            .map(|p| p.format_with(resolver))
            .collect::<Vec<_>>()
            .join(", ");
        format!("signal {}({})", self.name, params)
    }
}

impl fmt::Display for QMLSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_signature(&()))
    }
}

impl QMLMember for QMLMethod {
    fn name(&self) -> &str {
        &self.name
    }

    fn format_signature(&self, resolver: &dyn TypeNameResolver) -> String {
        let params = self
            .parameters
            .iter()
            .map(|p| p.format_with(resolver))
            .collect::<Vec<_>>()
            .join(", ");
        match &self.return_type {
            Some(ret) => format!(
                "function {}({}): {}",
                self.name,
                params,
                resolver.resolve_type_name(ret)
            ),
            None => format!("function {}({})", self.name, params),
        }
    }
}

impl fmt::Display for QMLMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_signature(&()))
    }
}

impl QMLType {
    pub fn is_creatable(&self) -> bool {
        matches!(self.kind, QMLTypeKind::Object { creatable: true })
    }

    pub fn is_value_type(&self) -> bool {
        matches!(self.kind, QMLTypeKind::ValueType)
    }

    pub fn is_anonymous(&self) -> bool {
        matches!(self.kind, QMLTypeKind::Anonymous)
    }
}

pub fn node_to_lsp_range(node: Node) -> Range {
    let start = node.start_position();
    let end = node.end_position();
    Range {
        start: Position {
            line: start.row as u32,
            character: start.column as u32,
        },
        end: Position {
            line: end.row as u32,
            character: end.column as u32,
        },
    }
}
