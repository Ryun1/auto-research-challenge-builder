//! `cost-model/check-koios.sh` against the saved Koios response it was pinned
//! from (`tests/data/koios_cli_protocol_params.json`, fetched 2026-12-04
//! 23:23:15 UTC, epoch 671) and edited copies of it. No network.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const SAVED: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/data/koios_cli_protocol_params.json"
);
const PIN_SHA: &str = "6b74a19b00bcca178a4c723c0ce871d41fc5c5a417d738798faea60930961b4e";

/// Runs the script on `response`; (exit code, the one JSON object on stdout).
fn check(response: &Path) -> (i32, Value) {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../cost-model/check-koios.sh");
    let out = Command::new(script)
        .env("CHECK_KOIOS_RESPONSE", response)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let v: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("stdout is not one JSON object ({e}): {stdout:?}"));
    assert!(v.is_object(), "{stdout}");
    (out.status.code().unwrap(), v)
}

/// Writes `contents` to a file under cargo's per-test scratch directory.
fn scratch(name: &str, contents: &[u8]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("check_koios");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, contents).unwrap();
    p
}

/// The saved response with `edit` applied.
fn edited(name: &str, edit: impl FnOnce(&mut Value)) -> PathBuf {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(SAVED).unwrap()).unwrap();
    edit(&mut v);
    scratch(name, serde_json::to_string_pretty(&v).unwrap().as_bytes())
}

fn assert_differs(v: &Value, code: i32, field: &str) {
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["ok"], false, "{v}");
    for (k, want_ok) in [
        ("prices_match", field != "prices_match"),
        ("max_tx_match", field != "max_tx_match"),
    ] {
        assert_eq!(v[k], want_ok, "{k} in {v}");
    }
}

#[test]
fn the_saved_response_matches_the_pin() {
    let (code, v) = check(Path::new(SAVED));
    assert_eq!(code, 0, "{v}");
    assert_eq!(
        v,
        serde_json::json!({
            "ok": true, "protocol_major": 11, "plutus_v3_params": 350,
            "plutus_v3_sha256": PIN_SHA, "prices_match": true, "max_tx_match": true,
        })
    );
    // Re-serialised (other layout, prices written as 5.77e-2 and 7.21e-5): same.
    let (code, v) = check(&edited("same.json", |_| {}));
    assert_eq!((code, v["ok"].clone()), (0, Value::Bool(true)), "{v}");
}

#[test]
fn one_parameter_changed_is_a_difference() {
    let (code, v) = check(&edited("param.json", |v| {
        let p = &mut v["costModels"]["PlutusV3"][57];
        *p = (p.as_i64().unwrap() + 1).into();
    }));
    assert_differs(&v, code, "plutus_v3_sha256");
    assert_eq!(v["plutus_v3_params"], 350);
    assert_ne!(v["plutus_v3_sha256"], PIN_SHA);
}

#[test]
fn the_count_changed_is_a_difference() {
    let (code, v) = check(&edited("count.json", |v| {
        v["costModels"]["PlutusV3"]
            .as_array_mut()
            .unwrap()
            .push(0.into());
    }));
    assert_differs(&v, code, "plutus_v3_params");
    assert_eq!(v["plutus_v3_params"], 351);
    let (code, v) = check(&edited("short.json", |v| {
        v["costModels"]["PlutusV3"].as_array_mut().unwrap().pop();
    }));
    assert_differs(&v, code, "plutus_v3_params");
    assert_eq!(v["plutus_v3_params"], 349);
}

#[test]
fn the_protocol_changed_is_a_difference() {
    let (code, v) = check(&edited("protocol.json", |v| {
        v["protocolVersion"]["major"] = 12.into();
    }));
    assert_differs(&v, code, "protocol_major");
    assert_eq!(v["protocol_major"], 12);
    assert_eq!(v["plutus_v3_sha256"], PIN_SHA);
}

#[test]
fn a_price_changed_is_a_difference() {
    let (code, v) = check(&edited("steps.json", |v| {
        v["executionUnitPrices"]["priceSteps"] = 0.0000722.into();
    }));
    assert_differs(&v, code, "prices_match");
    let (code, v) = check(&edited("memory.json", |v| {
        v["executionUnitPrices"]["priceMemory"] = 0.0578.into();
    }));
    assert_differs(&v, code, "prices_match");
}

#[test]
fn a_limit_changed_is_a_difference() {
    for (name, path, value) in [
        (
            "mem.json",
            ["maxTxExecutionUnits", "memory"],
            16_500_001_i64,
        ),
        ("cpu.json", ["maxTxExecutionUnits", "steps"], 14_000_000_000),
    ] {
        let (code, v) = check(&edited(name, |v| v[path[0]][path[1]] = value.into()));
        assert_differs(&v, code, "max_tx_match");
    }
    let (code, v) = check(&edited("size.json", |v| v["maxTxSize"] = 16_385.into()));
    assert_differs(&v, code, "max_tx_match");
}

#[test]
fn an_unreadable_or_foreign_response_cannot_be_checked() {
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("check_koios/does-not-exist.json");
    for (what, path) in [
        ("missing", missing),
        (
            "html",
            scratch("html.json", b"<html>502 Bad Gateway</html>"),
        ),
        ("empty", scratch("empty.json", b"")),
        (
            "truncated",
            scratch("truncated.json", b"{\"costModels\": {\"PlutusV3\": [1,"),
        ),
        (
            "no model",
            scratch("nomodel.json", b"{\"protocolVersion\": {\"major\": 11}}"),
        ),
        ("array", scratch("array.json", b"[]")),
    ] {
        let (code, v) = check(&path);
        assert_eq!(code, 2, "{what}: {v}");
        assert_eq!(v["ok"], false, "{what}: {v}");
        assert!(v["detail"].is_string(), "{what}: {v}");
    }
}

#[test]
fn koios_unreachable_cannot_be_checked() {
    // A `curl` that fails as an offline machine's would; no request is made.
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("check_koios/offline-bin");
    std::fs::create_dir_all(&bin).unwrap();
    let curl = bin.join("curl");
    std::fs::write(
        &curl,
        "#!/bin/sh\necho 'curl: (6) Could not resolve host' >&2\nexit 6\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../cost-model/check-koios.sh");
    let out = Command::new(script)
        .env_remove("CHECK_KOIOS_RESPONSE")
        .env("PATH", path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], false);
    assert!(
        v["detail"].as_str().unwrap().contains("cannot be reached"),
        "{v}"
    );
}
