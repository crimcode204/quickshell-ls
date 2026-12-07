use std::{fmt, str::FromStr};

use tower_lsp::lsp_types::{Location, Position, Range};
use tree_sitter::Node;

pub mod extractors;

pub enum QMLBasicType {
    Int,
    Real,
    Bool,
    String,
    Var,
}

pub enum QMLPropertyType {
    BuiltIn(QMLBasicType),
    Custom(String),
}

#[derive(Default, PartialEq, Eq)]
pub enum QMLPropertyModifier {
    #[default]
    None,
    Readonly,
    Required,
    Default,
}

pub struct QMLProperty {
    pub name: String,
    pub p_type: QMLPropertyType,
    pub modifier: QMLPropertyModifier,
    pub range: Option<Range>,
}

pub struct QMLParameter {
    pub name: String,
    pub p_type: Option<QMLPropertyType>,
}

pub struct QMLSignal {
    pub name: String,
    pub parameters: Vec<QMLParameter>,
    pub range: Option<Range>,
}

pub struct QMLMethod {
    pub name: String,
    pub return_type: Option<QMLPropertyType>,
    pub parameters: Vec<QMLParameter>,
    pub range: Option<Range>,
}

pub struct QMLComponent {
    pub cpp_name: String,
    pub qml_name: Option<String>,
    pub prototype: Option<String>,
    pub module: Option<String>,
    pub location: Option<Location>,

    pub properties: Vec<QMLProperty>,
    pub signals: Vec<QMLSignal>,
    pub methods: Vec<QMLMethod>,
}

impl FromStr for QMLBasicType {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "int" => Ok(Self::Int),
            "real" => Ok(Self::Real),
            "bool" => Ok(Self::Bool),
            "string" => Ok(Self::String),
            "var" => Ok(Self::Var),
            _ => Err(()),
        }
    }
}

impl fmt::Display for QMLBasicType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let basic_type_str = match self {
            QMLBasicType::Int => "int",
            QMLBasicType::Real => "real",
            QMLBasicType::Bool => "bool",
            QMLBasicType::String => "string",
            QMLBasicType::Var => "var",
        };
        write!(f, "{}", basic_type_str)
    }
}

impl From<String> for QMLPropertyType {
    fn from(value: String) -> Self {
        match QMLBasicType::from_str(&value) {
            Ok(basic_type) => Self::BuiltIn(basic_type),
            Err(_) => Self::Custom(value),
        }
    }
}

impl fmt::Display for QMLPropertyType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QMLPropertyType::BuiltIn(basic_type) => write!(f, "{}", basic_type),
            QMLPropertyType::Custom(custom) => write!(f, "{}", custom),
        }
    }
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

impl fmt::Display for QMLParameter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.p_type {
            Some(p_type) => write!(f, "{}: {}", self.name, p_type),
            None => write!(f, "{}", self.name),
        }
    }
}

impl fmt::Display for QMLSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let params = self
            .parameters
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        write!(f, "signal {}({})", self.name, params)
    }
}

impl fmt::Display for QMLMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let params = self
            .parameters
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        match &self.return_type {
            Some(ret) => write!(f, "function {}({}): {}", self.name, params, ret),
            None => write!(f, "function {}({})", self.name, params),
        }
    }
}

impl QMLComponent {
    pub fn name(&self) -> &str {
        match &self.qml_name {
            Some(name) => name,
            None => &self.cpp_name,
        }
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
