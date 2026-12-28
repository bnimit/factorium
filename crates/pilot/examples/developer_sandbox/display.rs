//! Host-only comparison of a literal or explicitly labeled display value.
use super::*;
use checks::Frame;
use std::io::Read;

pub(super) fn valid(label: &str, expected: &str) -> bool {
    text(label, 48)
        && label.trim() == label
        && label.chars().all(|c| c.is_alphanumeric() || c == ' ')
        && text(expected, 256)
        && expected.trim() == expected
        && !expected.contains(['\r', '\n', '\t', '\u{2028}', '\u{2029}'])
}

pub(super) fn matches(actual: &str, expected: &str, label: Option<&str>) -> bool {
    let Some(label) = label else {
        return actual == expected;
    };
    let value = actual.trim_matches(' ');
    valid(label, expected)
        && (value == expected
            || value
                .strip_prefix(label)
                .and_then(|rest| rest.trim_start_matches(' ').strip_prefix(':'))
                .is_some_and(|rest| rest.trim_start_matches(' ') == expected))
}

// Compare offline observations only. No worker, provider, ledger or saved pass.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Comparison {
    expected: Frame,
    observed: [Frame; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

fn classify(data: &[u8]) -> Result<&'static str> {
    let comparison: Comparison =
        serde_json::from_slice(data).map_err(|_| anyhow::anyhow!("Invalid frame comparison"))?;
    // Serde also decodes structs from positional arrays. Require named fields.
    ensure!(
        serde_json::from_slice::<Value>(data)? == serde_json::to_value(&comparison)?,
        "Expected named frame fields"
    );
    let Comparison {
        expected,
        observed: [a, b],
        label,
    } = comparison;
    ensure!(
        expected.valid() && a.valid() && b.valid(),
        "Invalid display frame"
    );
    ensure!(
        label
            .as_deref()
            .is_none_or(|name| valid(name, &expected.body)),
        "Invalid display rule"
    );
    Ok(if a != b {
        "replay"
    } else if a == expected {
        "exact"
    } else if a.title == expected.title
        && a.actions == expected.actions
        && matches(&a.body, &expected.body, label.as_deref())
    {
        "presentation"
    } else {
        "functional"
    })
}

pub(super) fn cli() -> Result<()> {
    let mut data = Vec::new();
    std::io::stdin().take(32769).read_to_end(&mut data)?;
    ensure!(data.len() <= 32768, "Comparison too large");
    let result = classify(&data)?;
    println!("{result}");
    ensure!(
        matches!(result, "exact" | "presentation"),
        "Screen comparison failed"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whole_values_only_with_one_declared_label() {
        for value in ["1", "Total:1", " Total :  1  ", " 1 "] {
            assert!(matches(value, "1", Some("Total")));
            assert_eq!(matches(value, "1", None), value == "1");
        }
        for value in [
            "10",
            "1.0",
            "Total: 01",
            "Total: -1",
            "total: 1",
            "Left: 1",
            "Total: 1 more",
            "Total: Total: 1",
            "Total:\n1",
            "Total: 1\t",
            "Total: 1\u{200b}",
        ] {
            assert!(!matches(value, "1", Some("Total")), "{value:?}");
        }
        assert!(!matches("Mode: Not ready", "Ready", Some("Mode")));
        assert!(matches("Time left: 01:02", "01:02", Some("Time left")));
        for label in ["", " ", ".*", "Status:", " label", "a\tb", "sk-secret"] {
            assert!(!valid(label, "1"));
        }
        assert!(!valid("Total", "1\n2"));
    }

    #[test]
    fn compare_frames_requires_consistent_replay_title_and_order() {
        let expected = json!({"title":"Tasks","body":"Open","actions":["Close","Reset"]});
        let mut labeled = expected.clone();
        labeled["body"] = json!("Stage: Open");
        let check = |a: &Value, b: &Value| {
            classify(
                &serde_json::to_vec(&json!({"expected":expected,"observed":[a,b],"label":"Stage"}))
                    .unwrap(),
            )
        };
        assert_eq!(check(&expected, &expected).unwrap(), "exact");
        assert_eq!(check(&labeled, &labeled).unwrap(), "presentation");
        assert_eq!(check(&labeled, &expected).unwrap(), "replay");
        for (key, v) in [
            ("title", json!("Other")),
            ("actions", json!(["Reset", "Close"])),
            ("actions", json!(["Close"])),
            ("actions", json!(["Close", "Reset", "Next"])),
            ("body", json!("Stage: Closed")),
        ] {
            let mut bad = labeled.clone();
            bad[key] = v;
            assert_eq!(check(&bad, &bad).unwrap(), "functional");
        }
        labeled["actions"] = json!(["Close", "Close"]);
        assert!(check(&labeled, &labeled).is_err());
        assert!(classify(b"{}").is_err());
        let array = json!(["Tasks", "Open", ["Close", "Reset"]]);
        let malformed = json!({"expected":array,"observed":[array,array]});
        assert!(classify(&serde_json::to_vec(&malformed).unwrap()).is_err());
    }
}
