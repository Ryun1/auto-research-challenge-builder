use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("version") => {
            let out = serde_json::json!({"kit": "uplc", "uplc_crate": uplc_kit::UPLC_CRATE});
            println!("{out}");
            ExitCode::SUCCESS
        }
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
