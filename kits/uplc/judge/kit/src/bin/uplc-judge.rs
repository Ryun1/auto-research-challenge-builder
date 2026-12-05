use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("version") => match uplc_kit::costs::mainnet() {
            Ok(c) => {
                let out = serde_json::json!({
                    "kit": "uplc",
                    "uplc_crate": uplc_kit::UPLC_CRATE,
                    "protocol_major": c.protocol_major,
                    "plutus_v3_params": c.plutus_v3.len(),
                    "plutus_v3_sha256": uplc_kit::costs::canonical_sha256(&c.plutus_v3),
                });
                println!("{out}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                let out = serde_json::json!({"ok": false, "detail": format!("cost model: {e}")});
                println!("{out}");
                ExitCode::from(1)
            }
        },
        _ => {
            let out = serde_json::json!({
                "ok": false,
                "detail": "usage: uplc-judge version",
            });
            println!("{out}");
            ExitCode::from(2)
        }
    }
}
