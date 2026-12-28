//! Diagnostics are host-defined. Neither parser text nor the generated module
//! can supply the instructions for a subsequent paid turn.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Syntax,
    StringLineBreak,
    UnterminatedString,
    UnterminatedTemplate,
    InvalidEscape,
    UnexpectedSemicolon,
    MissingComma,
    MissingBrace,
    MissingParenthesis,
    MissingBracket,
    MissingColon,
    MissingExpression,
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
            Self::StringLineBreak => {
                r#"Literal line break inside a quoted string. Use a plain separator or escape the newline as \n in JavaScript and \\n in JSON."#
            }
            Self::UnterminatedString => {
                "Close the string with its opening quote type. Escape any embedded quotes."
            }
            Self::UnterminatedTemplate => {
                "Close the template literal with a backtick and close each interpolation."
            }
            Self::InvalidEscape => {
                "Invalid escape sequence. Check hex or Unicode digits and double JavaScript backslashes in the JSON source field."
            }
            Self::UnexpectedSemicolon => {
                "Unexpected semicolon where a comma was expected. Remove it before the closing delimiter or separate adjacent items with a comma."
            }
            Self::MissingComma => {
                "A comma is missing between items. Check the preceding value and its closing delimiter."
            }
            Self::MissingBrace => "Expected a closing brace }. Close the object or function body.",
            Self::MissingParenthesis => {
                "Expected a closing parenthesis ). Check the function call or grouped expression."
            }
            Self::MissingBracket => "Expected a closing bracket ]. Close the array or index.",
            Self::MissingColon => "Expected a colon. Check the property or conditional expression.",
            Self::MissingExpression => {
                "Expected an expression. Supply the missing value before this position."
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
    fn offset(self, source: &str) -> Option<usize> {
        let (mut line, mut column) = (1, 1);
        let mut chars = source.char_indices().peekable();
        while let Some((offset, ch)) = chars.next() {
            if (line, column) == (self.line, self.column) {
                return Some(offset);
            }
            if matches!(ch, '\r' | '\n' | '\u{2028}' | '\u{2029}') {
                if ch == '\r' {
                    chars.next_if(|(_, next)| *next == '\n');
                }
                line += 1;
                column = 1;
            } else {
                column += ch.len_utf16();
            }
        }
        ((line, column) == (self.line, self.column)).then_some(source.len())
    }
    pub fn fits(self, source: &str) -> bool {
        self.offset(source).is_some()
    }

    pub(super) fn strategy(self, occurrence: usize) -> &'static str {
        if occurrence == 1 {
            return "Fix the reported location and recheck the whole module.";
        }
        match self.rule {
            Rule::StringLineBreak
            | Rule::UnterminatedString
            | Rule::UnterminatedTemplate
            | Rule::InvalidEscape => {
                "Repeated string error. Replace the failing expression with plain quoted text and a single-line separator such as ' | '. Avoid escapes and templates."
            }
            Rule::UnexpectedSemicolon
            | Rule::MissingComma
            | Rule::MissingBrace
            | Rule::MissingBracket
            | Rule::MissingParenthesis
            | Rule::MissingColon
            | Rule::MissingExpression
            | Rule::Syntax => {
                "Repeated syntax error. Rebuild the affected statement using simple const values. Check every delimiter and object separator."
            }
            _ => {
                "Repeated validation failure. Replace the offending construct with a simpler supported expression and check every occurrence."
            }
        }
    }

    // The excerpt is untrusted data in the same input as the screened source.
    // Do not interpolate it into instructions, timeline guidance or the ledger.
    pub(super) fn repair(self, source: &str, occurrence: usize) -> Value {
        let mut detail = self.detail();
        if let Some(at) = self.offset(source) {
            let start = source[..at]
                .char_indices()
                .rev()
                .nth(47)
                .map_or(0, |(i, _)| i);
            let end = source[at..]
                .char_indices()
                .nth(48)
                .map_or(source.len(), |(i, _)| at + i);
            detail["excerpt"] = json!(&source[start..end]);
        }
        detail["occurrence"] = json!(occurrence);
        detail["strategy"] = json!(self.strategy(occurrence));
        detail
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
