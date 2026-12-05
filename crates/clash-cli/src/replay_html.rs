//! Offline HTML5 Canvas Interactive Battle Replay Viewer generator.
//!
//! Consumes the shared v1 `ReplayTrace` JSON schema produced by `clash-engine`
//! and emits self-contained, zero-dependency HTML pages (and reusable CSS/JS
//! bundles for Base and Army Dossier modals).

use std::fmt::Write as _;
use std::path::Path;

use clash_data::json::Json;
use clash_data::wire;

pub const TEMPLATE: &str = include_str!("replay_viewer.html");

const DATA_PLACEHOLDER: &str = "/*REPLAY_DATA*/null";
const TITLE_PLACEHOLDER: &str = "/*REPLAY_TITLE*/Clash Lab — Battle Replay Viewer";
const STYLE_START: &str = "/*CLASH_REPLAY_STYLE_START*/";
const STYLE_END: &str = "/*CLASH_REPLAY_STYLE_END*/";
const ENGINE_START: &str = "/*CLASH_REPLAY_ENGINE_START*/";
const ENGINE_END: &str = "/*CLASH_REPLAY_ENGINE_END*/";

/// Validated metadata summary extracted from a v1 `ReplayTrace` JSON object.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceSummary {
    pub version: u32,
    pub town_hall: u32,
    pub duration_s: f64,
    pub stars: u8,
    pub destruction: f64,
    pub result: String,
    pub attacker_label: String,
    pub base_label: String,
    pub buildings: usize,
    pub walls: usize,
    pub traps: usize,
    pub frames: usize,
}

/// Validate a v1 `ReplayTrace` JSON object and return its headline summary.
pub fn validate_trace(trace: &Json) -> Result<TraceSummary, String> {
    let Json::Obj(_) = trace else {
        return Err("ReplayTrace must be a JSON object".to_owned());
    };
    let version = trace
        .get("version")
        .and_then(|value| match value {
            Json::Num(n) if n.is_finite() && *n >= 1.0 && n.fract() == 0.0 => Some(*n as u32),
            _ => None,
        })
        .ok_or_else(|| "ReplayTrace missing valid integer `version`".to_owned())?;
    if version != 1 {
        return Err(format!(
            "unsupported ReplayTrace version {version}; expected 1"
        ));
    }
    if let Some(encoding) = trace.get("encoding").filter(|v| !v.is_null()) {
        match encoding.opt_str() {
            Some("delta" | "full") => {}
            _ => {
                return Err(
                    "ReplayTrace `encoding` must be `\"delta\"` or `\"full\"` when present"
                        .to_owned(),
                );
            }
        }
    }
    if let Some(unit_defs) = trace.get("unit_defs").filter(|v| !v.is_null()) {
        if !matches!(unit_defs, Json::Arr(_)) {
            return Err("ReplayTrace `unit_defs` must be an array when present".to_owned());
        }
    }
    let town_hall = trace
        .get("th")
        .and_then(|value| match value {
            Json::Num(n) if n.is_finite() && *n >= 1.0 && n.fract() == 0.0 => Some(*n as u32),
            _ => None,
        })
        .ok_or_else(|| "ReplayTrace missing valid integer `th`".to_owned())?;
    let duration_s = trace
        .get("duration_s")
        .and_then(|value| match value {
            Json::Num(n) if n.is_finite() && *n >= 0.0 => Some(*n),
            _ => None,
        })
        .ok_or_else(|| "ReplayTrace missing finite non-negative `duration_s`".to_owned())?;
    let stars = trace
        .get("stars")
        .and_then(|value| match value {
            Json::Num(n) if n.is_finite() && (0.0..=3.0).contains(n) && n.fract() == 0.0 => {
                Some(*n as u8)
            }
            _ => None,
        })
        .ok_or_else(|| "ReplayTrace missing valid `stars` in 0..=3".to_owned())?;
    let destruction = trace
        .get("destruction")
        .and_then(|value| match value {
            Json::Num(n) if n.is_finite() && (0.0..=100.0).contains(n) => Some(*n),
            _ => None,
        })
        .ok_or_else(|| "ReplayTrace missing valid `destruction` in 0..=100".to_owned())?;
    let frames = trace
        .get("frames")
        .and_then(|value| match value {
            Json::Arr(items) => Some(items),
            _ => None,
        })
        .ok_or_else(|| "ReplayTrace missing `frames` array".to_owned())?;
    if frames.is_empty() {
        return Err("ReplayTrace `frames` array must not be empty".to_owned());
    }
    let mut prev_t = f64::NEG_INFINITY;
    for (index, frame) in frames.iter().enumerate() {
        let t = frame
            .get("t")
            .and_then(|value| match value {
                Json::Num(n) if n.is_finite() && *n >= 0.0 => Some(*n),
                _ => None,
            })
            .ok_or_else(|| format!("ReplayTrace frame[{index}] missing non-negative `t`"))?;
        if t < prev_t {
            return Err(format!(
                "ReplayTrace frame[{index}] timestamp {t} precedes previous frame {prev_t}"
            ));
        }
        prev_t = t;
    }
    let buildings = match trace.get("buildings") {
        Some(Json::Arr(items)) => items.len(),
        _ => return Err("ReplayTrace missing `buildings` array".to_owned()),
    };
    let walls = match trace.get("walls") {
        Some(Json::Arr(items)) => items.len(),
        None => 0,
        _ => return Err("ReplayTrace `walls` must be an array".to_owned()),
    };
    let traps = match trace.get("traps") {
        Some(Json::Arr(items)) => items.len(),
        None => 0,
        _ => return Err("ReplayTrace `traps` must be an array".to_owned()),
    };
    Ok(TraceSummary {
        version,
        town_hall,
        duration_s,
        stars,
        destruction,
        result: wire::text(trace, "result", "unknown").to_owned(),
        attacker_label: wire::text(trace, "attacker_label", "Attacker").to_owned(),
        base_label: wire::text(trace, "base_label", "Base").to_owned(),
        buildings,
        walls,
        traps,
        frames: frames.len(),
    })
}

/// Extract the reusable CSS and `ClashReplayViewer` JS engine blocks from
/// `replay_viewer.html` so Base and Army Dossiers can embed clickable replay
/// modals without duplicating the canvas renderer.
pub fn extract_embed_assets() -> Result<(&'static str, &'static str), String> {
    let style = slice_between(TEMPLATE, STYLE_START, STYLE_END)
        .ok_or_else(|| "replay_viewer.html missing style embed markers".to_owned())?;
    let script = slice_between(TEMPLATE, ENGINE_START, ENGINE_END)
        .ok_or_else(|| "replay_viewer.html missing engine embed markers".to_owned())?;
    Ok((style, script))
}

fn slice_between<'a>(haystack: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = haystack.find(start)? + start.len();
    let tail = &haystack[from..];
    let len = tail.find(end)?;
    Some(&tail[..len])
}

/// Format a destruction percentage cleanly: exact integer percentages (matching
/// Clash of Clans / `BattleResult.destruction`) omit trailing `.0`, while legacy
/// fractional traces retain 1 decimal place.
pub fn format_destruction_pct(destruction: f64) -> String {
    if !destruction.is_finite() {
        return "0%".to_owned();
    }
    let rounded = destruction.round();
    if (destruction - rounded).abs() < 1e-6 {
        format!("{}%", rounded as i64)
    } else {
        format!("{destruction:.1}%")
    }
}

/// Escape inline JSON so `<`, `>`, and JS line separators cannot terminate or
/// corrupt an inline `<script>` tag while remaining 100% valid RFC 8259 JSON.
/// Integer-valued numbers are emitted without trailing `.0` for compact HTML.
pub fn safe_inline_json(value: &Json) -> String {
    fn write_escaped_str(out: &mut String, s: &str) {
        out.push('"');
        for ch in s.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '<' => out.push_str("\\u003c"),
                '>' => out.push_str("\\u003e"),
                '\u{2028}' => out.push_str("\\u2028"),
                '\u{2029}' => out.push_str("\\u2029"),
                c if (c as u32) < 0x20 => {
                    let _ = write!(out, "\\u{:04x}", c as u32);
                }
                c => out.push(c),
            }
        }
        out.push('"');
    }

    fn write_compact(out: &mut String, value: &Json) {
        match value {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => {
                if !n.is_finite() {
                    out.push_str("null");
                } else {
                    let v = if *n == 0.0 { 0.0 } else { *n };
                    if v.fract() == 0.0 && v.abs() < 9_007_199_254_740_992.0 {
                        let _ = write!(out, "{}", v as i64);
                    } else {
                        let _ = write!(out, "{v}");
                    }
                }
            }
            Json::Str(s) => write_escaped_str(out, s),
            Json::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_compact(out, item);
                }
                out.push(']');
            }
            Json::Obj(fields) => {
                out.push('{');
                for (i, (k, v)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_escaped_str(out, k);
                    out.push(':');
                    write_compact(out, v);
                }
                out.push('}');
            }
        }
    }

    let mut out = String::with_capacity(4096);
    write_compact(&mut out, value);
    out
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Render a standalone offline HTML5 replay viewer for a single `ReplayTrace`.
pub fn render_replay_html(trace: &Json, title: Option<&str>) -> Result<String, String> {
    let summary = validate_trace(trace)?;
    let default_title = format!(
        "Replay: {} vs {} (TH{}, {}★ {})",
        summary.attacker_label,
        summary.base_label,
        summary.town_hall,
        summary.stars,
        format_destruction_pct(summary.destruction)
    );
    let doc_title = title.unwrap_or(&default_title);
    let payload = safe_inline_json(trace);
    Ok(TEMPLATE
        .replacen(TITLE_PLACEHOLDER, &escape_html(doc_title), 1)
        .replacen(DATA_PLACEHOLDER, &payload, 1))
}

/// Render a standalone offline HTML5 replay viewer containing multiple tabbed
/// replays (e.g., best / median / worst simulated attacks).
pub fn render_multi_replay_html(
    replays: &[(&str, &Json)],
    title: Option<&str>,
) -> Result<String, String> {
    if replays.is_empty() {
        return Err("at least one ReplayTrace is required".to_owned());
    }
    let mut entries = Vec::with_capacity(replays.len());
    for (label, trace) in replays {
        validate_trace(trace)?;
        entries.push(wire::obj([
            ("label", wire::string(*label)),
            ("trace", (*trace).clone()),
        ]));
    }
    let bundle = wire::obj([("replays", Json::Arr(entries))]);
    let doc_title = title.unwrap_or("Clash Lab — Battle Replays");
    let payload = safe_inline_json(&bundle);
    Ok(TEMPLATE
        .replacen(TITLE_PLACEHOLDER, &escape_html(doc_title), 1)
        .replacen(DATA_PLACEHOLDER, &payload, 1))
}

/// Write a standalone single-battle replay HTML file to `out_path`.
pub fn write_replay_html(
    trace: &Json,
    out_path: &Path,
    title: Option<&str>,
) -> Result<TraceSummary, String> {
    let summary = validate_trace(trace)?;
    let html = render_replay_html(trace, title)?;
    write_text(out_path, &html)?;
    Ok(summary)
}

/// Write a standalone multi-replay HTML file to `out_path`.
pub fn write_multi_replay_html(
    replays: &[(&str, &Json)],
    out_path: &Path,
    title: Option<&str>,
) -> Result<usize, String> {
    let html = render_multi_replay_html(replays, title)?;
    write_text(out_path, &html)?;
    Ok(replays.len())
}

fn write_text(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    std::fs::write(path, content).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clash_data::json;

    fn sample_trace_json() -> Json {
        json::parse(
            r#"{
              "version": 1,
              "th": 17,
              "duration_s": 124.5,
              "stars": 2,
              "destruction": 84.2,
              "result": "defeat",
              "attacker_label": "RC-Charge Root Riders",
              "base_label": "Candidate #12",
              "buildings": [
                {"id": 1, "name": "Town Hall", "kind": "th", "x": 20.0, "y": 20.0, "w": 4, "h": 4, "max_hp": 10400.0, "is_defense": true, "is_th": true, "is_cc": false, "hidden": false}
              ],
              "walls": [[18, 18]],
              "traps": [{"id": 1, "name": "Giga Bomb", "x": 22.0, "y": 19.0, "radius": 3.5}],
              "frames": [
                {
                  "t": 0.0,
                  "destruction": 0.0,
                  "stars": 0,
                  "units": [{"id": 1, "name": "Royal Champion", "team": "att", "air": false, "hero": true, "x": 12.0, "y": 19.8, "hp": 4600.0, "max_hp": 4600.0, "invis": false, "tx": 18.0, "ty": 20.0}],
                  "b_hp": [[1, 10400.0]],
                  "w_dead": [],
                  "traps_triggered": [],
                  "fields": [],
                  "projectiles": [],
                  "events": []
                },
                {
                  "t": 12.0,
                  "destruction": 14.5,
                  "stars": 0,
                  "units": [{"id": 1, "name": "Royal Champion", "team": "att", "air": false, "hero": true, "x": 14.2, "y": 19.8, "hp": 3100.0, "max_hp": 4600.0, "invis": true, "tx": 18.0, "ty": 20.0}],
                  "b_hp": [[1, 8200.0]],
                  "w_dead": [0],
                  "traps_triggered": [1],
                  "fields": [{"kind": "invis", "x": 13.5, "y": 19.5, "r": 4.5}],
                  "projectiles": [{"kind": "fireball", "x0": 10.0, "y0": 12.0, "x1": 18.0, "y1": 20.0, "p": 0.5}],
                  "events": [{"kind": "ability", "x": 14.2, "y": 19.8, "label": "Electro Boots"}]
                }
              ]
            }"#,
        )
        .expect("valid sample replay json")
    }

    #[test]
    fn validates_v1_contract_and_renders_standalone_html() {
        let trace = sample_trace_json();
        let summary = validate_trace(&trace).expect("sample trace should validate");
        assert_eq!(summary.version, 1);
        assert_eq!(summary.town_hall, 17);
        assert_eq!(summary.stars, 2);
        assert_eq!(summary.frames, 2);
        assert_eq!(summary.buildings, 1);
        assert_eq!(summary.walls, 1);
        assert_eq!(summary.traps, 1);

        let html = render_replay_html(&trace, None).expect("render replay html");
        assert!(html.contains("<!doctype html>"));
        assert!(html.contains("RC-Charge Root Riders"));
        assert!(html.contains("ClashReplayViewer"));
        assert!(!html.contains(DATA_PLACEHOLDER));
        assert!(!html.contains("/*REPLAY_TITLE*/"));
    }

    #[test]
    fn rejects_invalid_version_empty_frames_and_nonmonotonic_time() {
        let mut bad_ver = sample_trace_json();
        wire::put(&mut bad_ver, "version", wire::num(2.0));
        assert!(validate_trace(&bad_ver).is_err());

        let mut empty = sample_trace_json();
        wire::put(&mut empty, "frames", Json::Arr(Vec::new()));
        assert!(validate_trace(&empty).is_err());

        let mut nonmono = sample_trace_json();
        if let Some(Json::Arr(frames)) = match &mut nonmono {
            Json::Obj(fields) => fields
                .iter_mut()
                .find(|(k, _)| k == "frames")
                .map(|(_, v)| v),
            _ => None,
        } {
            wire::put(&mut frames[0], "t", wire::num(20.0));
        }
        assert!(validate_trace(&nonmono).is_err());
    }

    #[test]
    fn escapes_script_tags_and_preserves_valid_rfc8259_json() {
        let mut trace = sample_trace_json();
        wire::put(
            &mut trace,
            "attacker_label",
            wire::string("</script><!--<img src=x>\u{2028}\u{2029}"),
        );
        let inline = safe_inline_json(&trace);
        assert!(!inline.contains("</script>"));
        assert!(!inline.contains("<!--"));
        assert!(inline.contains("\\u003c/script\\u003e"));
        assert!(inline.contains("\\u003c!--"));
        assert!(inline.contains("\\u2028"));
        assert!(inline.contains("\\u2029"));
        let reparsed = json::parse(&inline).expect("escaped inline payload must stay valid JSON");
        assert_eq!(
            wire::text(&reparsed, "attacker_label", ""),
            "</script><!--<img src=x>\u{2028}\u{2029}"
        );
        let html = render_replay_html(&trace, Some("Test <Title>")).expect("render");
        assert!(html.contains("\\u003c/script\\u003e"));
        assert!(html.contains("Test &lt;Title&gt;"));
    }

    #[test]
    fn extracts_reusable_embed_assets_and_renders_multi_replay() {
        let (style, script) = extract_embed_assets().expect("embed assets");
        assert!(style.contains(".crv-root"));
        assert!(script.contains("window.ClashReplayViewer"));
        let trace = sample_trace_json();
        let html = render_multi_replay_html(&[("Best", &trace), ("Worst", &trace)], Some("Suite"))
            .expect("multi render");
        assert!(html.contains("\"replays\""));
        assert!(html.contains("Best"));
        assert!(html.contains("Worst"));
    }

    #[test]
    fn validates_delta_encoded_trace_and_formats_integer_destruction_compactly() {
        let delta = json::parse(
            r#"{
              "version": 1,
              "encoding": "delta",
              "th": 17,
              "duration_s": 143.7,
              "stars": 1,
              "destruction": 72,
              "result": "victory",
              "attacker_label": "RC-Charge RR",
              "base_label": "Hardened #1",
              "buildings": [
                {"id": 1, "name": "Town Hall", "kind": "th", "x": 20, "y": 20, "w": 4, "h": 4, "max_hp": 10400, "is_defense": true, "is_th": true}
              ],
              "walls": [[18, 18]],
              "traps": [{"id": 1, "name": "Giga Bomb", "x": 22, "y": 19, "radius": 3.5}],
              "unit_defs": [[5, "Royal Champion", 4, 5568]],
              "frames": [
                {"t": 0, "destruction": 0, "stars": 0, "units": [[5, 8.78, 34.69, 5568]]},
                {"t": 0.25, "units": [[5, 9.12, 34.01, 4685, 20, 20, 1]], "b_hp": [[1, 8200]], "w_dead": [0], "traps_triggered": [1], "fields": [["invis", 9.1, 34, 4.5]], "projectiles": [[10, 20, 15, 22, 0.5]]},
                {"t": 143.7, "destruction": 72, "stars": 1}
              ]
            }"#,
        )
        .expect("parse delta trace");
        let summary = validate_trace(&delta).expect("delta trace should validate");
        assert_eq!(summary.destruction, 72.0);
        assert_eq!(summary.frames, 3);
        assert_eq!(format_destruction_pct(summary.destruction), "72%");
        assert_eq!(format_destruction_pct(84.2), "84.2%");

        let inline = safe_inline_json(&delta);
        assert!(inline.contains("\"destruction\":72"));
        assert!(!inline.contains("10400.0"));
        assert!(!inline.contains("5568.0"));
        let html = render_replay_html(&delta, None).expect("render delta html");
        assert!(html.contains("1★ 72%"));
        assert!(!html.contains("72.0%"));
    }
}
