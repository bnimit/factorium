use factorium_domain::{PROFILE, validate};
use serde_json::{Value, json};

#[test]
fn admits_the_synthetic_import() {
    validate(PROFILE).unwrap();
}

#[test]
fn rejects_expanded_authority_and_unknown_inputs() {
    for (path, replacement) in [
        ("/network", json!("public")),
        ("/mode", json!("live")),
        ("/external_writes", json!(true)),
        ("/allowed_data", json!(["synthetic", "approved_public"])),
        ("/consent", json!("assumed")),
        ("/tenant", json!("another_tenant")),
        ("/project", json!("other_project")),
        ("/workflow_version", json!(2)),
        ("/owners/reviewer", json!("fixture_operator")),
        ("/owners/on_call", json!("")),
        ("/risk", json!("unknown")),
        ("/issue/criterion", json!("AC7")),
        ("/issue/history/1/expected_layers", json!(2)),
        ("/rules", json!(["C1", "C2"])),
        ("/run_usd_micros", json!(15000001)),
        ("/run_usd_micros", json!(0)),
    ] {
        let mut v: Value = serde_json::from_str(PROFILE).unwrap();
        *v.pointer_mut(path).unwrap() = replacement;
        assert!(validate(&v.to_string()).is_err(), "accepted {path}");
    }
}

#[test]
fn rejects_malformed_or_extra_connection_fields() {
    assert!(validate("{").is_err());
    let mut v: Value = serde_json::from_str(PROFILE).unwrap();
    v["repository_url"] = json!("https://example.invalid");
    assert!(validate(&v.to_string()).is_err());
}
