use crate::args::ViewArgs;
use crate::metadata_helpers::bit_len_from_metadata;
use bitstreams_core::adat::{ADAT_FRAME_SYMBOL_BITS, ADAT_SYNC_SYMBOLS};
use bitstreams_core::format::{read_bits_packed, read_metadata, Protocol, StreamMetadata};
use bitstreams_core::wave::derive_bit_period_ns;
use serde::Serialize;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};

const VIEW_TIMESCALE_NS: u64 = 1;
const VIEWER_HTML: &str = include_str!("viewer_app.html");

#[derive(Debug, Clone, Serialize)]
struct Transition {
    t: u64,
    v: i64,
}

#[derive(Debug, Clone, Serialize)]
struct Lane {
    name: String,
    #[serde(rename = "type")]
    lane_type: String,
    transitions: Vec<Transition>,
}

#[derive(Debug, Clone, Serialize)]
struct Mapping {
    bit_period_ns: u64,
    sample_rate_hz: u32,
}

#[derive(Debug, Clone, Serialize)]
struct TracePayload {
    protocol: String,
    timescale_ns: u64,
    duration_ns: u64,
    bit_count: usize,
    mapping: Mapping,
    lanes: Vec<Lane>,
}

pub fn run_view(args: ViewArgs) -> Result<(), String> {
    let md = read_metadata(&args.in_meta)?;
    let bit_len = bit_len_from_metadata(&md)?;
    let bits = read_bits_packed(&args.in_bin, bit_len)?;
    let trace = normalize_trace(&md, &bits)?;

    let meta_json = serde_json::to_vec(&md).map_err(|e| e.to_string())?;
    let trace_json = serde_json::to_vec(&trace).map_err(|e| e.to_string())?;

    let bind_port = parse_port_arg(&args.port)?;
    let listener = TcpListener::bind((args.host.as_str(), bind_port))
        .map_err(|e| format!("failed to bind {}:{}: {e}", args.host, bind_port))?;
    let actual_addr = listener.local_addr().map_err(|e| e.to_string())?;

    let url = format!(
        "http://{}:{}/",
        host_for_display(&actual_addr),
        actual_addr.port()
    );
    println!("viewer running at {url}");
    std::io::stdout().flush().map_err(|e| e.to_string())?;

    if !args.no_open {
        let _ = open_browser(&url);
    }

    for stream in listener.incoming() {
        match stream {
            Ok(mut s) => {
                if let Err(e) = handle_conn(&mut s, &meta_json, &trace_json) {
                    eprintln!("viewer request error: {e}");
                }
            }
            Err(e) => {
                eprintln!("viewer accept error: {e}");
            }
        }
    }

    Ok(())
}

fn host_for_display(addr: &SocketAddr) -> String {
    match addr.ip() {
        std::net::IpAddr::V4(v4) => v4.to_string(),
        std::net::IpAddr::V6(v6) => format!("[{v6}]"),
    }
}

fn parse_port_arg(port: &str) -> Result<u16, String> {
    if port.eq_ignore_ascii_case("auto") {
        return Ok(0);
    }
    let parsed = port
        .parse::<u16>()
        .map_err(|_| "--port must be an integer in 0..65535 or 'auto'".to_string())?;
    Ok(parsed)
}

fn handle_conn(stream: &mut TcpStream, meta_json: &[u8], trace_json: &[u8]) -> Result<(), String> {
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(());
    }
    let req = std::str::from_utf8(&buf[..n]).map_err(|e| e.to_string())?;
    let mut lines = req.lines();
    let first = lines
        .next()
        .ok_or_else(|| "malformed HTTP request".to_string())?;
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    if method != "GET" {
        write_resp(
            stream,
            405,
            "text/plain; charset=utf-8",
            b"method not allowed",
        )?;
        return Ok(());
    }

    match path {
        "/" => write_resp(
            stream,
            200,
            "text/html; charset=utf-8",
            VIEWER_HTML.as_bytes(),
        )?,
        "/api/meta" => write_resp(stream, 200, "application/json", meta_json)?,
        "/api/trace" => write_resp(stream, 200, "application/json", trace_json)?,
        _ => write_resp(stream, 404, "text/plain; charset=utf-8", b"not found")?,
    }

    Ok(())
}

fn write_resp(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> Result<(), String> {
    let status_txt = match status {
        200 => "OK",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Internal Server Error",
    };
    let header = format!(
        "HTTP/1.1 {status} {status_txt}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(header.as_bytes())
        .and_then(|_| stream.write_all(body))
        .map_err(|e| e.to_string())
}

fn open_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

fn normalize_trace(md: &StreamMetadata, bits: &[u8]) -> Result<TracePayload, String> {
    let expected_len = bit_len_from_metadata(md)?;
    if bits.len() != expected_len {
        return Err(format!(
            "bitstream length mismatch: metadata expects {expected_len} bits, got {}",
            bits.len()
        ));
    }

    let bit_period_ns = derive_bit_period_ns(md, bits.len(), VIEW_TIMESCALE_NS)?;
    let duration_ns = bit_period_ns.saturating_mul(bits.len() as u64);

    let mut lanes = Vec::<Lane>::new();
    lanes.push(build_data_lane(bits, bit_period_ns));
    lanes.push(build_bit_clk_lane(bits.len(), bit_period_ns));
    lanes.push(build_sample_strobe_lane(bits.len(), bit_period_ns));

    match md.protocol {
        Protocol::Adat => {
            lanes.push(build_pulse_lane(
                "frame_start",
                bits.len(),
                bit_period_ns,
                ADAT_FRAME_SYMBOL_BITS,
            ));
            lanes.push(build_slot_lane(bits.len(), bit_period_ns));
        }
        Protocol::SpdifRaw => {
            lanes.push(build_pulse_lane(
                "subframe_start",
                bits.len(),
                bit_period_ns,
                32,
            ));
            lanes.push(build_channel_lr_lane(bits.len(), bit_period_ns));
        }
        Protocol::SpdifBmc => {
            lanes[0].name = "line_sample(data)".to_string();
            lanes.push(build_line_index_lane(bits.len(), bit_period_ns));
        }
    }

    Ok(TracePayload {
        protocol: protocol_name(md.protocol).to_string(),
        timescale_ns: VIEW_TIMESCALE_NS,
        duration_ns,
        bit_count: bits.len(),
        mapping: Mapping {
            bit_period_ns,
            sample_rate_hz: md.sample_rate_hz,
        },
        lanes,
    })
}

fn protocol_name(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Adat => "adat",
        Protocol::SpdifRaw => "spdif-raw",
        Protocol::SpdifBmc => "spdif-bmc",
    }
}

fn build_data_lane(bits: &[u8], bit_period_ns: u64) -> Lane {
    let mut trans = Vec::new();
    let mut prev = -1i64;
    for (i, bit) in bits.iter().enumerate() {
        let v = (*bit & 1) as i64;
        if i == 0 || v != prev {
            trans.push(Transition {
                t: i as u64 * bit_period_ns,
                v,
            });
            prev = v;
        }
    }
    Lane {
        name: "data".to_string(),
        lane_type: "binary".to_string(),
        transitions: trans,
    }
}

fn build_bit_clk_lane(bit_count: usize, bit_period_ns: u64) -> Lane {
    let mut trans = Vec::with_capacity(bit_count.saturating_mul(2).saturating_add(1));
    let half = (bit_period_ns / 2).max(1);
    trans.push(Transition { t: 0, v: 0 });
    for i in 0..bit_count {
        let start = i as u64 * bit_period_ns;
        trans.push(Transition {
            t: start + half,
            v: 1,
        });
        trans.push(Transition {
            t: start + bit_period_ns,
            v: 0,
        });
    }
    Lane {
        name: "bit_clk".to_string(),
        lane_type: "binary".to_string(),
        transitions: trans,
    }
}

fn build_sample_strobe_lane(bit_count: usize, bit_period_ns: u64) -> Lane {
    let mut trans = Vec::with_capacity(bit_count.saturating_mul(2).saturating_add(1));
    let pulse = (bit_period_ns / 4).max(1);
    trans.push(Transition { t: 0, v: 0 });
    for i in 0..bit_count {
        let start = i as u64 * bit_period_ns;
        trans.push(Transition { t: start, v: 1 });
        trans.push(Transition {
            t: start + pulse,
            v: 0,
        });
    }
    Lane {
        name: "sample_strobe".to_string(),
        lane_type: "binary".to_string(),
        transitions: trans,
    }
}

fn build_pulse_lane(name: &str, bit_count: usize, bit_period_ns: u64, every_bits: usize) -> Lane {
    let mut trans = vec![Transition { t: 0, v: 0 }];
    let pulse = (bit_period_ns / 4).max(1);
    for i in 0..bit_count {
        if i.is_multiple_of(every_bits) {
            let start = i as u64 * bit_period_ns;
            trans.push(Transition { t: start, v: 1 });
            trans.push(Transition {
                t: start + pulse,
                v: 0,
            });
        }
    }
    Lane {
        name: name.to_string(),
        lane_type: "binary".to_string(),
        transitions: trans,
    }
}

fn build_slot_lane(bit_count: usize, bit_period_ns: u64) -> Lane {
    let mut trans = Vec::new();
    let frame_bits = ADAT_FRAME_SYMBOL_BITS;
    let mut prev = -1i64;
    for i in 0..bit_count {
        let within = i % frame_bits;
        let slot = if within < ADAT_SYNC_SYMBOLS.len() {
            0
        } else {
            let coded = within - ADAT_SYNC_SYMBOLS.len();
            if coded >= 240 {
                7
            } else {
                (coded / 30).min(7)
            }
        };
        let v = slot as i64;
        if i == 0 || v != prev {
            trans.push(Transition {
                t: i as u64 * bit_period_ns,
                v,
            });
            prev = v;
        }
    }
    Lane {
        name: "adat_slot".to_string(),
        lane_type: "index".to_string(),
        transitions: trans,
    }
}

fn build_channel_lr_lane(bit_count: usize, bit_period_ns: u64) -> Lane {
    let mut trans = Vec::new();
    let mut prev = -1i64;
    for i in 0..bit_count {
        let v = ((i / 32) % 2) as i64;
        if i == 0 || v != prev {
            trans.push(Transition {
                t: i as u64 * bit_period_ns,
                v,
            });
            prev = v;
        }
    }
    Lane {
        name: "channel_lr".to_string(),
        lane_type: "binary".to_string(),
        transitions: trans,
    }
}

fn build_line_index_lane(bit_count: usize, bit_period_ns: u64) -> Lane {
    let mut trans = Vec::with_capacity(bit_count);
    for i in 0..bit_count {
        trans.push(Transition {
            t: i as u64 * bit_period_ns,
            v: i as i64,
        });
    }
    Lane {
        name: "line_index".to_string(),
        lane_type: "index".to_string(),
        transitions: trans,
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_trace;
    use bitstreams_core::adat::ADAT_FRAME_SYMBOL_BITS;
    use bitstreams_core::format::{
        AdatOptions, Protocol, SpdifBmcOptions, SpdifRawOptions, StreamMetadata,
    };

    fn md_adat(bit_len: usize) -> StreamMetadata {
        StreamMetadata {
            protocol: Protocol::Adat,
            sample_rate_hz: 48_000,
            channels: 8,
            sample_bits: 24,
            frame_count: 1,
            smux: Some("1x".to_string()),
            bit_rate_hz: None,
            line_sample_rate_hz: None,
            options: serde_json::to_value(AdatOptions {
                adat_format: "strict-v3".to_string(),
                bit_len,
                smux_factor: 1,
                wire_encoding: "nrzi-level".to_string(),
                frame_symbol_len: ADAT_FRAME_SYMBOL_BITS,
                user_bits_mode: "fixed-tc0-midi0-smux-res0".to_string(),
                source_sample_bits: 24,
                source_frame_count: 1,
                source_channel_count: 8,
            })
            .expect("opts"),
            checksum_xor32: 0,
        }
    }

    fn md_raw(bit_len: usize) -> StreamMetadata {
        StreamMetadata {
            protocol: Protocol::SpdifRaw,
            sample_rate_hz: 48_000,
            channels: 2,
            sample_bits: 24,
            frame_count: 8,
            smux: None,
            bit_rate_hz: Some(3_072_000.0),
            line_sample_rate_hz: None,
            options: serde_json::to_value(SpdifRawOptions { bit_len }).expect("opts"),
            checksum_xor32: 0,
        }
    }

    fn md_bmc(bit_len: usize) -> StreamMetadata {
        StreamMetadata {
            protocol: Protocol::SpdifBmc,
            sample_rate_hz: 48_000,
            channels: 2,
            sample_bits: 24,
            frame_count: 8,
            smux: None,
            bit_rate_hz: Some(3_072_000.0),
            line_sample_rate_hz: Some(10_000_000.0),
            options: serde_json::to_value(SpdifBmcOptions {
                line_bit_len: bit_len,
                raw_bit_len: None,
            })
            .expect("opts"),
            checksum_xor32: 0,
        }
    }

    fn assert_monotonic(trace: &super::TracePayload) {
        for lane in &trace.lanes {
            let mut prev = 0u64;
            for (idx, tr) in lane.transitions.iter().enumerate() {
                if idx > 0 {
                    assert!(tr.t >= prev, "lane {} not monotonic", lane.name);
                }
                prev = tr.t;
            }
        }
    }

    #[test]
    fn normalize_adat_has_required_lanes_and_monotonic_ts() {
        let bits = vec![0u8; ADAT_FRAME_SYMBOL_BITS * 2];
        let trace = normalize_trace(&md_adat(bits.len()), &bits).expect("trace");
        let names = trace
            .lanes
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>();
        assert!(names.contains(&"data"));
        assert!(names.contains(&"bit_clk"));
        assert!(names.contains(&"sample_strobe"));
        assert!(names.contains(&"frame_start"));
        assert!(names.contains(&"adat_slot"));
        assert_monotonic(&trace);
    }

    #[test]
    fn normalize_spdif_raw_has_required_lanes_and_monotonic_ts() {
        let bits = vec![1u8; 128];
        let trace = normalize_trace(&md_raw(bits.len()), &bits).expect("trace");
        let names = trace
            .lanes
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>();
        assert!(names.contains(&"data"));
        assert!(names.contains(&"bit_clk"));
        assert!(names.contains(&"sample_strobe"));
        assert!(names.contains(&"subframe_start"));
        assert!(names.contains(&"channel_lr"));
        assert_monotonic(&trace);
    }

    #[test]
    fn normalize_spdif_bmc_has_required_lanes_and_monotonic_ts() {
        let bits = vec![0u8; 64];
        let trace = normalize_trace(&md_bmc(bits.len()), &bits).expect("trace");
        let names = trace
            .lanes
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>();
        assert!(names.contains(&"line_sample(data)"));
        assert!(names.contains(&"bit_clk"));
        assert!(names.contains(&"sample_strobe"));
        assert!(names.contains(&"line_index"));
        assert_monotonic(&trace);
    }

    #[test]
    fn normalize_rejects_bit_len_mismatch() {
        let md = md_raw(10);
        let err = normalize_trace(&md, &[0u8; 9]).expect_err("must fail");
        assert!(err.contains("bitstream length mismatch"));
    }

    #[test]
    fn normalize_rejects_invalid_adat_options() {
        let mut md = md_adat(4);
        md.options = serde_json::json!({"bit_len":"bad"});
        let err = normalize_trace(&md, &[0u8; 4]).expect_err("must fail");
        assert!(err.contains("metadata options parse error"));
    }

    #[test]
    fn normalize_rejects_missing_bmc_line_rate() {
        let mut md = md_bmc(8);
        md.line_sample_rate_hz = None;
        let err = normalize_trace(&md, &[0u8; 8]).expect_err("must fail");
        assert!(err.contains("line_sample_rate_hz"));
    }
}
