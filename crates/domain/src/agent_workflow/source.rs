use super::issue;
use anyhow::Result;

pub const MAX_SOURCE: usize = 8192;
// Includes the JSON envelope and escaped characters. Ordinary replies stay at 8 KiB.
pub const MAX_CANDIDATE_REPLY: usize = 24 * 1024;

pub(super) fn fit(source: &mut String, limit: usize) -> Result<()> {
    let size = source.len();
    if size <= limit {
        return Ok(());
    }
    if let Some(smaller) = compact(source)
        && smaller.len() <= limit
    {
        *source = smaller;
        return Ok(());
    }
    Err(issue("candidate_size",format!(
        "Source is {size} UTF-8 bytes. Limit {limit}. Reduce by at least {} bytes. Return the complete module with the same behavior and addressed IDs.",size-limit
    )).into())
}

// Conservative whitespace-only pass for the supported JS subset. Never merge
// tokens or change line terminators, quoted text or escape sequences. Skip
// constructs that need a full lexer (including templates and /.../).
fn compact(input: &str) -> Option<String> {
    if input.contains(['/', '`', '#'])
        || input.contains("<!--")
        || input.contains("-->")
        || input.contains("toString")
    {
        return None;
    }
    let mut out = String::with_capacity(input.len());
    let mut quote = None;
    let mut space = false;
    let mut line_start = true;
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        if let Some(delim) = quote {
            out.push(c);
            if c == '\\' {
                out.push(chars.next()?);
            } else if c == delim {
                quote = None;
            }
            continue;
        }
        match c {
            ' ' | '\t' => {
                space = !line_start;
                continue;
            }
            '\r' | '\n' | '\u{2028}' | '\u{2029}' => {
                line_start = true;
                space = false;
            }
            _ => {
                if space {
                    out.push(' ');
                    space = false;
                }
                line_start = false;
                if c == '\'' || c == '"' {
                    quote = Some(c);
                }
                if c == '\\' {
                    return None;
                }
            }
        }
        out.push(c);
    }
    quote.is_none().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whitespace_does_not_change_strings_tokens_or_automatic_semicolons() {
        let code = "   return    \r\n   'a   b\\'   c'  +  +x  \n";
        assert_eq!(compact(code).unwrap(), "return\r\n'a   b\\'   c' + +x\n");
        for uncertain in [
            "//  Literal",
            "x / y",
            "return 'unclosed",
            "return \\x",
            "x.toString()",
            "return \u{60}a   b\u{60}",
        ] {
            assert!(compact(uncertain).is_none());
        }
    }
}
