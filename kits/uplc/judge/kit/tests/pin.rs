#[test]
fn uplc_is_pinned_exactly() {
    let lock =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../Cargo.lock")).unwrap();
    let uplc: Vec<&str> = lock
        .split("[[package]]")
        .filter(|p| p.contains("\nname = \"uplc\"\n"))
        .collect();
    assert_eq!(uplc.len(), 1);
    assert!(uplc[0].contains("\nversion = \"1.1.24\"\n"));
}

#[test]
fn version_prints_one_json_object() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_uplc-judge"))
        .arg("version")
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["uplc_crate"], "1.1.24");
}
