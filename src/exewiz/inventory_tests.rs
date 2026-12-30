use super::*;
use serde_json::{Value, json};

fn row() -> Value {
    json!({
        "info": {
            "id": "org.example.a", "name": "Alpha", "version": "1.2.3",
            "signer": null, "digest": "a".repeat(64), "targets": ["web"]
        },
        "path": std::env::temp_dir().join("a.ewiz"), "installed": true
    })
}

#[test]
fn inventory_and_full_list_have_the_same_required_fields() {
    let mut entry = row();
    assert!(parse_list(b"[]").unwrap().is_empty());
    for signed in [false, true] {
        if signed {
            entry["info"]["signer"] = json!("d".repeat(64));
            entry["approved"] = json!(true);
            entry["updates"] = json!(false);
        }
        let apps = parse_list(json!([entry]).to_string().as_bytes()).unwrap();
        assert_eq!(apps[0].info.signer.is_some(), signed);
        assert_eq!(apps[0].info.digest, "a".repeat(64));
    }
}

#[test]
fn malformed_rows_never_hide_installed_apps() {
    let invalid = |v: Value| assert!(parse_list(v.to_string().as_bytes()).is_err(), "{v}");
    invalid(json!([row(), {}]));
    invalid(json!([row(), row()]));
    for key in ["name", "id", "version", "signer", "digest"] {
        let mut entry = row();
        entry["info"].as_object_mut().unwrap().remove(key);
        invalid(json!([entry]));
    }
    for (field, value) in [
        ("signer", "oops"),
        ("digest", ""),
        ("id", "--option"),
        ("name", " "),
        ("version", "unknown"),
    ] {
        let mut entry = row();
        entry["info"][field] = json!(value);
        invalid(json!([entry]));
    }
    let mut entry = row();
    entry["installed"] = json!(false);
    invalid(json!([entry]));
    entry = row();
    entry["path"] = json!("relative.ewiz");
    invalid(json!([entry]));
}

#[test]
fn only_the_old_clap_option_error_allows_fallback() {
    let old = b"error: unexpected argument '--inventory' found\n\nUsage: ewiz list\n";
    assert!(unsupported_inventory(Some(2), old));
    assert!(!unsupported_inventory(Some(1), old));
    assert!(!unsupported_inventory(None, old));
    assert!(!unsupported_inventory(Some(2), b"error: inventory failed"));
    assert!(!unsupported_inventory(
        Some(2),
        b"error: unexpected argument '--other' found"
    ));
}
