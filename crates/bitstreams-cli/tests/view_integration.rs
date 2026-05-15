use assert_cmd::prelude::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

fn run_ok(args: &[&str]) {
    let mut cmd = Command::cargo_bin("bitstreams").expect("binary");
    cmd.args(args);
    cmd.assert().success();
}

fn run_fail(args: &[&str], needle: &str) {
    let mut cmd = Command::cargo_bin("bitstreams").expect("binary");
    cmd.args(args);
    cmd.assert()
        .failure()
        .stderr(predicates::str::contains(needle));
}

fn p(root: &Path, rel: &str) -> PathBuf {
    root.join(rel)
}

fn make_artifacts(tmp: &TempDir) -> (PathBuf, PathBuf) {
    let bin = p(tmp.path(), "spdif_raw.bin");
    let meta = p(tmp.path(), "spdif_raw.json");
    run_ok(&[
        "gen",
        "spdif-raw",
        "--pattern",
        "seq:aa,55,00,ff",
        "--frames",
        "64",
        "--channels",
        "2",
        "--sample-rate",
        "48000",
        "--sample-bits",
        "24",
        "--out-bin",
        bin.to_str().expect("bin path"),
        "--out-meta",
        meta.to_str().expect("meta path"),
    ]);
    (bin, meta)
}

fn spawn_view(bin: &Path, meta: &Path, port: &str) -> (Child, String) {
    let mut cmd = Command::cargo_bin("bitstreams").expect("binary");
    cmd.args([
        "view",
        "--in-bin",
        bin.to_str().expect("bin path"),
        "--in-meta",
        meta.to_str().expect("meta path"),
        "--host",
        "127.0.0.1",
        "--port",
        port,
        "--no-open",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let mut child = cmd.spawn().expect("spawn view");
    let stdout = child.stdout.take().expect("stdout pipe");
    let mut reader = BufReader::new(stdout);

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut line = String::new();
    loop {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("timeout waiting for viewer URL");
        }
        line.clear();
        let n = reader.read_line(&mut line).expect("read line");
        if n == 0 {
            thread::sleep(Duration::from_millis(20));
            continue;
        }
        if line.contains("viewer running at http") {
            break;
        }
    }

    let url = line
        .split_whitespace()
        .last()
        .expect("url token")
        .trim()
        .to_string();

    // Return stdout pipe so process keeps ownership? Put back by leaking reader.
    // Child can continue without parent consuming stdout further.
    drop(reader);
    (child, url)
}

fn parse_host_port(url: &str) -> (&str, u16) {
    let trimmed = url.strip_prefix("http://").expect("http prefix");
    let host_port = trimmed.strip_suffix('/').unwrap_or(trimmed);
    let mut split = host_port.rsplitn(2, ':');
    let port = split
        .next()
        .expect("port")
        .parse::<u16>()
        .expect("u16 port");
    let host = split.next().expect("host");
    (host, port)
}

fn http_get(url: &str, path: &str) -> (u16, String) {
    let (host, port) = parse_host_port(url);
    let mut stream = TcpStream::connect((host, port)).expect("connect");
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).expect("write req");

    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).expect("read resp");
    let text = String::from_utf8_lossy(&buf).to_string();

    let mut lines = text.lines();
    let status_line = lines.next().expect("status line");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse::<u16>()
        .expect("u16 status");

    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (status, body)
}

fn stop_child(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn view_auto_port_allows_parallel_instances_and_endpoints() {
    let tmp = TempDir::new().expect("tempdir");
    let (bin, meta) = make_artifacts(&tmp);

    let (c1, url1) = spawn_view(&bin, &meta, "auto");
    let (c2, url2) = spawn_view(&bin, &meta, "auto");

    let (_, p1) = parse_host_port(&url1);
    let (_, p2) = parse_host_port(&url2);
    assert_ne!(p1, p2, "auto-port viewers should bind distinct ports");

    for url in [&url1, &url2] {
        let (status_root, body_root) = http_get(url, "/");
        assert_eq!(status_root, 200);
        assert!(body_root.contains("Bitstreams Viewer"));

        let (status_meta, body_meta) = http_get(url, "/api/meta");
        assert_eq!(status_meta, 200);
        let meta_json: serde_json::Value = serde_json::from_str(&body_meta).expect("meta json");
        assert_eq!(meta_json["protocol"], "spdif-raw");

        let (status_trace, body_trace) = http_get(url, "/api/trace");
        assert_eq!(status_trace, 200);
        let trace_json: serde_json::Value = serde_json::from_str(&body_trace).expect("trace json");
        assert_eq!(trace_json["protocol"], "spdif-raw");
        assert!(trace_json["lanes"].is_array());
        assert!(trace_json["bit_count"].as_u64().unwrap_or(0) > 0);
    }

    stop_child(c1);
    stop_child(c2);
}

#[test]
fn view_explicit_port_success_and_clear_occupied_port_error() {
    let tmp = TempDir::new().expect("tempdir");
    let (bin, meta) = make_artifacts(&tmp);

    let free_probe = TcpListener::bind(("127.0.0.1", 0)).expect("bind probe");
    let free_port = free_probe.local_addr().expect("addr").port();
    drop(free_probe);

    let (child, url) = spawn_view(&bin, &meta, &free_port.to_string());
    let (_, actual_port) = parse_host_port(&url);
    assert_eq!(actual_port, free_port);
    stop_child(child);

    let occupied = TcpListener::bind(("127.0.0.1", 0)).expect("bind occupied");
    let occupied_port = occupied.local_addr().expect("addr").port();
    run_fail(
        &[
            "view",
            "--in-bin",
            bin.to_str().expect("bin"),
            "--in-meta",
            meta.to_str().expect("meta"),
            "--host",
            "127.0.0.1",
            "--port",
            &occupied_port.to_string(),
            "--no-open",
        ],
        "failed to bind",
    );
}
