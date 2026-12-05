//! The challenge harness: the challenge-specific interface lives in `iface`.

pub mod iface;

/// What `verify` and `bench` print until they are implemented.
pub fn not_implemented() -> std::process::ExitCode {
    println!(
        "{}",
        serde_json::json!({"ok": false, "infra": true, "detail": "not implemented"})
    );
    std::process::ExitCode::from(2)
}
