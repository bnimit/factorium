//! Diagnostics are host-defined. Neither parser text nor the generated module
//! can supply the instructions for a subsequent paid turn.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Syntax,
    Exports,
    Identifier,
    Parameters,
    Scope,
    Index,
    Call,
    JsonStringify,
    Locals,
    Operator,
    Construct,
}
impl Rule {
    fn instruction(self) -> &'static str {
        match self {
            Self::Syntax => {
                "Fix the JavaScript syntax and close all functions, brackets and strings."
            }
            Self::Exports => {
                "Export only two named functions, view(state) and update(state, action). Remove imports and top-level statements."
            }
            Self::Identifier => {
                "Use plain identifiers and ordinary property names. Avoid reserved object properties."
            }
            Self::Parameters => {
                "Use plain parameters without defaults, rest, destructuring or modifiers."
            }
            Self::Scope => "Use only function parameters and locally declared const values.",
            Self::Index => {
                "Use a dot property or numeric literal index. Replace dynamic indexing with explicit conditions."
            }
            Self::Call => {
                "Replace this call with an allowed function or method from the JavaScript list."
            }
            Self::JsonStringify => {
                "JSON.stringify is unsupported. Build display text with string concatenation or array.join instead."
            }
            Self::Locals => "Use initialized const variables in the function body.",
            Self::Operator => {
                "Use a supported operator and return new state without assignments or increments."
            }
            Self::Construct => {
                "Replace this construct with a supported expression, const declaration, if or return."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CodeRejection {
    pub rule: Rule,
    line: usize,
    column: usize,
}

impl CodeRejection {
    // TypeScript reports one-based UTF-16 columns after conversion in the worker.
    pub fn fits(self, source: &str) -> bool {
        let lines = source.replace("\r\n", "\n");
        self.line
            .checked_sub(1)
            .and_then(|i| lines.split(['\n', '\r', '\u{2028}', '\u{2029}']).nth(i))
            .is_some_and(|line| (1..=1 + line.encode_utf16().count()).contains(&self.column))
    }
    pub fn detail(self) -> Value {
        json!({"rule":self.rule,"line":self.line,"column":self.column,"guidance":self.to_string()})
    }
}
impl std::fmt::Display for CodeRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "app.mjs line {}, column {}. {}",
            self.line,
            self.column,
            self.rule.instruction()
        )
    }
}
impl std::error::Error for CodeRejection {}
