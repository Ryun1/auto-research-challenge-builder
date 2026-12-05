//! `uplc-judge differential` and the differential's scripts, run as CI runs
//! them. The Haskell executable itself is never fetched or run here: on a
//! developer's machine the differential says it did not run (exit 3).

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const KIT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

fn differential_dir() -> PathBuf {
    Path::new(KIT).join("differential")
}

/// The JSON objects on stdout, one per line.
fn json_lines(out: &Output) -> Vec<Value> {
    String::from_utf8(out.stdout.clone())
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect()
}

fn judge(args: &[&str]) -> (i32, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_uplc-judge"))
        .args(args)
        .output()
        .unwrap();
    let lines = json_lines(&out);
    assert_eq!(lines.len(), 1, "{lines:?}");
    (out.status.code().unwrap(), lines[0].clone())
}

fn toy_args(uplc: &str) -> Vec<String> {
    let d = differential_dir();
    vec![
        "differential".into(),
        "--program".into(),
        d.join("programs/base.flat.hex").to_str().unwrap().into(),
        "--cases".into(),
        d.join("toy-cases.json").to_str().unwrap().into(),
        "--uplc".into(),
        uplc.into(),
    ]
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
#[test]
fn off_linux_the_cli_says_not_run_and_exits_3() {
    let args = toy_args("/bin/sh");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, v) = judge(&args);
    assert_eq!(code, 3);
    assert_eq!(v["ran"], false);
    assert_eq!(v["ok"], Value::Null);
    assert_eq!(
        v["detail"],
        "not run: the pinned Haskell uplc 1.65.0.0 exists only for x86_64 Linux; the differential runs in CI"
    );
    // It does nothing else: not even a usage error.
    assert_eq!(judge(&["differential"]).0, 3);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn on_linux_an_executable_that_is_not_the_pinned_one_is_refused() {
    let args = toy_args("/bin/sh");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, v) = judge(&args);
    assert_eq!(code, 2, "{v}");
    assert!(v["error"].as_str().unwrap().contains("sha256"), "{v}");
    let (code, _) = judge(&["differential", "--program"]);
    assert_eq!(code, 2);
}

fn bash(script: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new("bash");
    cmd.arg(script).args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let p = std::env::temp_dir().join(format!(
            "uplc-differential-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn run_ci_never_reports_success_without_a_comparison() {
    let script = differential_dir().join("run-ci.sh");
    let judge = env!("CARGO_BIN_EXE_uplc-judge");
    let out = bash(&script, &["/bin/sh", judge], &[]);
    let lines = json_lines(&out);
    // 6 toy programs and 6 probes, then the summary.
    assert_eq!(lines.len(), 13, "{lines:?}");
    let summary = &lines[12];
    assert_eq!(summary["ok"], false);
    let want = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        2
    } else {
        3
    };
    assert_eq!(out.status.code(), Some(want), "{summary}");
    assert_eq!(summary["exit"], want);
    assert_eq!(summary["agreed"], 0);

    // A copy with nothing to compare exits 3.
    let d = Dir::new("empty");
    std::fs::create_dir_all(d.0.join("programs")).unwrap();
    std::fs::create_dir_all(d.0.join("probes")).unwrap();
    std::fs::copy(&script, d.0.join("run-ci.sh")).unwrap();
    std::fs::copy(
        differential_dir().join("toy-cases.json"),
        d.0.join("toy-cases.json"),
    )
    .unwrap();
    let out = bash(&d.0.join("run-ci.sh"), &["/bin/sh", judge], &[]);
    assert_eq!(out.status.code(), Some(3));
    let lines = json_lines(&out);
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0]["detail"].as_str().unwrap().contains("nothing"),
        "{}",
        lines[0]
    );

    let out = bash(&script, &[], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(json_lines(&out).len(), 1);
}

#[test]
fn fetch_refuses_off_a_github_linux_runner_before_any_download() {
    let d = Dir::new("refuse");
    let script = differential_dir().join("fetch-uplc.sh");
    // GITHUB_ACTIONS=false makes this refuse on every machine, CI included.
    let target = d.0.join("u");
    let out = bash(
        &script,
        &[target.to_str().unwrap()],
        &[("GITHUB_ACTIONS", "false")],
    );
    assert_eq!(out.status.code(), Some(3));
    let lines = json_lines(&out);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["ok"], false);
    assert!(lines[0]["detail"]
        .as_str()
        .unwrap()
        .starts_with("refused: "));
    assert!(!target.exists(), "nothing is created");
}

/// A one-shot HTTP server on 127.0.0.1 serving `body` to every request.
fn serve(body: Vec<u8>) -> (String, std::thread::JoinHandle<usize>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/uplc-test",
        listener.local_addr().unwrap().port()
    );
    let h = std::thread::spawn(move || {
        let mut served = 0;
        listener.set_nonblocking(false).unwrap();
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&body);
            served += 1;
        }
        served
    });
    (url, h)
}

fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(b))
}

#[test]
fn fetch_checks_size_and_sha256_against_a_test_pin() {
    let script = differential_dir().join("fetch-uplc.sh");
    let body = b"#!/bin/sh\necho fake\n".to_vec();
    let fetch = |name: &str, size: usize, sha: &str, url: Option<&str>| {
        let d = Dir::new(name);
        let (served_url, h) = serve(body.clone());
        let url = url.unwrap_or(&served_url).to_string();
        let pin = d.0.join("test.pin");
        std::fs::write(
            &pin,
            format!("version=0.0.0\nasset=uplc-test\nurl={url}\nsize={size}\nsha256={sha}\n"),
        )
        .unwrap();
        let target = d.0.join("u");
        let out = bash(
            &script,
            &[target.to_str().unwrap()],
            &[
                ("CB_UPLC_FETCH_TEST_PIN", pin.to_str().unwrap()),
                ("GITHUB_ACTIONS", "false"),
            ],
        );
        if url == served_url {
            // Unblock the server if the script never connected.
            let _ = std::net::TcpStream::connect(
                served_url
                    .trim_start_matches("http://")
                    .split('/')
                    .next()
                    .unwrap(),
            );
            h.join().unwrap();
        }
        let lines = json_lines(&out);
        assert_eq!(lines.len(), 1, "{lines:?}");
        let file = target.join("uplc-test");
        let exists = file.exists();
        let exec = exists && {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o111 != 0
        };
        let leftovers = std::fs::read_dir(&target).map(|r| r.count()).unwrap_or(0);
        (
            out.status.code().unwrap(),
            lines[0].clone(),
            exists,
            exec,
            leftovers,
        )
    };
    let sha = sha256_hex(&body);
    let (code, v, exists, exec, n) = fetch("ok", body.len(), &sha, None);
    assert_eq!(
        (code, &v["ok"], exists, exec, n),
        (0, &Value::Bool(true), true, true, 1),
        "{v}"
    );
    assert_eq!(v["sha256"], sha.as_str());
    let (code, v, exists, _, n) = fetch("badsha", body.len(), &"0".repeat(64), None);
    assert_eq!(
        (code, &v["ok"], exists, n),
        (1, &Value::Bool(false), false, 0),
        "{v}"
    );
    let (code, v, exists, _, n) = fetch("badsize", body.len() + 1, &sha, None);
    assert_eq!(
        (code, &v["ok"], exists, n),
        (1, &Value::Bool(false), false, 0),
        "{v}"
    );
    // A test pin may only point at this machine, and never at the real executable.
    let (code, v, exists, _, _) = fetch("remote", body.len(), &sha, Some("https://example.com/x"));
    assert_eq!((code, exists), (3, false), "{v}");
    let real = "8a994a18a0b270ff03d01fa1c55421eba798174cd7cdc9d76089e97949f66633";
    let (code, v, exists, _, _) = fetch("real", body.len(), real, None);
    assert_eq!((code, exists), (3, false), "{v}");
}
