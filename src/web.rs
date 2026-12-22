//! Built-in zero-dependency HTTP + JSON API server for the Geister Hub Desktop UI.

use crate::analytics::{compute_analytics_json, run_league_cb, run_swiss_cb};
use crate::arena::{count_wld, play_series};
use crate::atp::{compute_atp_json};
use crate::evolve::{run_co_evolution_cb, run_fine_tune_cb, run_self_evolution_cb, timestamp_tag};
use crate::replay::{list_replay_files, parse_games_json};
use crate::roster::{find_ai, find_evolvable, AiCmd, EVOLVABLES, ROSTER};
use crate::tournament::run_knockout_cb;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

const UI_HTML: &str = include_str!("ui.html");

struct SharedState {
    running: bool,
    task_name: String,
    logs: Vec<String>,
    events: Vec<(String, String, String)>, // (kind, title, detail)
    last_error: String,
}

impl SharedState {
    fn push_log(&mut self, msg: String) {
        self.logs.push(msg);
        if self.logs.len() > 600 {
            let drain = self.logs.len() - 600;
            self.logs.drain(0..drain);
        }
    }

    fn push_event(&mut self, kind: &str, title: String, detail: String) {
        self.events.insert(0, (kind.to_string(), title, detail));
        if self.events.len() > 80 {
            self.events.truncate(80);
        }
    }
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&String::from_utf8_lossy(&bytes[i + 1..i + 3]), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(url_decode(k), url_decode(v));
        }
    }
    map
}

fn send_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn send_json(stream: &mut TcpStream, json: &str) {
    send_response(stream, "200 OK", "application/json; charset=utf-8", json.as_bytes());
}

fn status_json(base_dir: &Path, state: &Arc<Mutex<SharedState>>) -> String {
    let st = state.lock().unwrap();
    let roster_json: Vec<String> = ROSTER
        .iter()
        .map(|e| {
            let ok = base_dir.join(e.rel_bin).exists();
            format!(
                "{{\"key\":\"{}\",\"name\":\"{}\",\"mode\":\"{}\",\"ok\":{}}}",
                json_escape(e.key),
                json_escape(e.name),
                json_escape(e.mode),
                ok
            )
        })
        .collect();
    let evo_json: Vec<String> = EVOLVABLES
        .iter()
        .map(|e| format!("\"{}\"", json_escape(e.key)))
        .collect();
    let logs_json: Vec<String> = st.logs.iter().map(|l| format!("\"{}\"", json_escape(l))).collect();
    let events_json: Vec<String> = st
        .events
        .iter()
        .map(|(k, t, d)| {
            format!(
                "{{\"kind\":\"{}\",\"title\":\"{}\",\"detail\":\"{}\"}}",
                json_escape(k),
                json_escape(t),
                json_escape(d)
            )
        })
        .collect();
    format!(
        "{{\"running\":{},\"task\":\"{}\",\"lastError\":\"{}\",\"roster\":[{}],\"evolvables\":[{}],\"logs\":[{}],\"events\":[{}]}}",
        st.running,
        json_escape(&st.task_name),
        json_escape(&st.last_error),
        roster_json.join(","),
        evo_json.join(","),
        logs_json.join(","),
        events_json.join(",")
    )
}

fn replays_list_json(base_dir: &Path) -> String {
    let files = list_replay_files(&base_dir.join("棋譜紀錄"));
    let items: Vec<String> = files
        .iter()
        .take(60)
        .map(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            let kind = if name.starts_with("knockout_") {
                "淘汰賽"
            } else if name.starts_with("league_") {
                "聯賽"
            } else {
                "單挑"
            };
            format!(
                "{{\"name\":\"{}\",\"kind\":\"{}\"}}",
                json_escape(&name),
                kind
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

fn start_task(
    state: &Arc<Mutex<SharedState>>,
    stop_flag: &Arc<AtomicBool>,
    task_name: String,
    kind: &'static str,
    f: impl FnOnce(Arc<Mutex<SharedState>>, Arc<AtomicBool>) + Send + 'static,
) -> Result<(), String> {
    {
        let mut st = state.lock().unwrap();
        if st.running {
            return Err(format!("已有任務執行中：{}", st.task_name));
        }
        st.running = true;
        st.task_name = task_name.clone();
        st.last_error.clear();
        st.logs.clear();
        st.push_log(format!("▶ 啟動任務：{}", task_name));
        st.push_event(kind, task_name.clone(), "已開始執行...".to_string());
    }
    stop_flag.store(false, Ordering::SeqCst);
    let st_c = Arc::clone(state);
    let sf_c = Arc::clone(stop_flag);
    thread::spawn(move || {
        f(Arc::clone(&st_c), sf_c);
        let mut st = st_c.lock().unwrap();
        st.running = false;
        let done_name = st.task_name.clone();
        st.task_name.clear();
        st.push_log(format!("■ 任務結束：{}", done_name));
    });
    Ok(())
}

fn default_workers() -> usize {
    thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4)
}

fn handle_client(
    mut stream: TcpStream,
    base_dir: Arc<PathBuf>,
    state: Arc<Mutex<SharedState>>,
    stop_flag: Arc<AtomicBool>,
) {
    let mut buf = [0u8; 8192];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_path = parts.next().unwrap_or("/");
    let (path, query_s) = raw_path.split_once('?').unwrap_or((raw_path, ""));
    let query = parse_query(query_s);

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            send_response(&mut stream, "200 OK", "text/html; charset=utf-8", UI_HTML.as_bytes());
        }
        ("GET", "/api/status") => {
            let j = status_json(&base_dir, &state);
            send_json(&mut stream, &j);
        }
        ("GET", "/api/atp") => {
            let window = query.get("window").and_then(|s| s.parse::<usize>().ok()).unwrap_or(12);
            let all = query.get("all").map(|s| s == "1" || s == "true").unwrap_or(false);
            let j = compute_atp_json(&base_dir, window, all);
            send_json(&mut stream, &j);
        }
        ("GET", "/api/opening_book") => {
            let p = base_dir.join("開局庫").join("opening_book.json");
            match fs::read_to_string(&p) {
                Ok(text) => send_json(&mut stream, &text),
                Err(_) => send_json(&mut stream, "{\"error\":\"尚未建立 opening_book.json\"}"),
            }
        }
        ("GET", "/api/analytics") => {
            let j = compute_analytics_json(&base_dir);
            send_json(&mut stream, &j);
        }
        ("POST", "/api/run/swiss") => {
            let excl = query.get("exclude").cloned().unwrap_or_else(|| "v0,v3,v6,v12".into());
            let rounds = query.get("rounds").and_then(|s| s.parse().ok()).unwrap_or(5).max(1);
            let games = query.get("games").and_then(|s| s.parse().ok()).unwrap_or(20).max(2);
            let ms = query.get("ms").and_then(|s| s.parse().ok()).unwrap_or(450).max(5);
            let workers = default_workers();
            let bd = Arc::clone(&base_dir);
            let res = start_task(&state, &stop_flag, format!("瑞士制正式模擬賽（{} 輪 × {} 局, {}ms）", rounds, games, ms), "淘汰賽", move |st, sf| {
                let st_l = Arc::clone(&st);
                let mut cb = |line: String| {
                    let mut s = st_l.lock().unwrap();
                    if line.contains("總冠軍") {
                        s.push_event("淘汰賽", "瑞士制冠軍出爐".into(), line.trim().to_string());
                    }
                    s.push_log(line);
                };
                run_swiss_cb(&bd, &excl, rounds, games, ms, workers, false, &sf, &mut cb);
                if !sf.load(Ordering::SeqCst) {
                    let _ = compute_atp_json(&bd, 12, false);
                    let mut s = st.lock().unwrap();
                    s.push_log("✓ ATP 滾動積分已自動結算並更新 ATP排名榜.md".into());
                    s.push_event("淘汰賽", "ATP 積分自動結算".into(), "瑞士制完賽後已自動更新".into());
                }
            });
            match res {
                Ok(()) => send_json(&mut stream, "{\"ok\":true}"),
                Err(e) => send_json(&mut stream, &format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape(&e))),
            }
        }
        ("POST", "/api/run/league") => {
            let excl = query.get("exclude").cloned().unwrap_or_else(|| "v0,v3,v6,v12".into());
            let games = query.get("games").and_then(|s| s.parse().ok()).unwrap_or(6).max(2);
            let ms = query.get("ms").and_then(|s| s.parse().ok()).unwrap_or(40).max(5);
            let workers = default_workers();
            let bd = Arc::clone(&base_dir);
            let res = start_task(&state, &stop_flag, format!("巡迴循環聯賽（每組 {} 局, {}ms）", games, ms), "淘汰賽", move |st, sf| {
                let st_l = Arc::clone(&st);
                let mut cb = |line: String| {
                    let mut s = st_l.lock().unwrap();
                    if line.contains("總冠軍") {
                        s.push_event("淘汰賽", "巡迴聯賽冠軍出爐".into(), line.trim().to_string());
                    }
                    s.push_log(line);
                };
                run_league_cb(&bd, &excl, games, ms, workers, &sf, &mut cb);
                if !sf.load(Ordering::SeqCst) {
                    let _ = compute_atp_json(&bd, 12, false);
                    let mut s = st.lock().unwrap();
                    s.push_log("✓ ATP 滾動積分已自動結算並更新 ATP排名榜.md".into());
                    s.push_event("淘汰賽", "ATP 積分自動結算".into(), "巡迴聯賽完賽後已自動更新".into());
                }
            });
            match res {
                Ok(()) => send_json(&mut stream, "{\"ok\":true}"),
                Err(e) => send_json(&mut stream, &format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape(&e))),
            }
        }
        ("GET", "/api/replays") => {
            let j = replays_list_json(&base_dir);
            send_json(&mut stream, &j);
        }
        ("GET", "/api/replay") => {
            let fname = query.get("file").map(|s| s.as_str()).unwrap_or("");
            if fname.contains('/') || fname.contains('\\') || fname.contains("..") || fname.is_empty() {
                send_json(&mut stream, "{\"error\":\"檔名無效\"}");
            } else {
                let p = base_dir.join("棋譜紀錄").join(fname);
                let j = parse_games_json(&p);
                send_json(&mut stream, &j);
            }
        }
        ("POST", "/api/open_replays") => {
            let _ = std::process::Command::new("open").arg(base_dir.join("棋譜紀錄")).spawn();
            send_json(&mut stream, "{\"ok\":true}");
        }
        ("POST", "/api/stop") => {
            stop_flag.store(true, Ordering::SeqCst);
            let mut st = state.lock().unwrap();
            st.push_log("⏹ 已送出停止訊號（將於目前小回合結束後停止）".into());
            send_json(&mut stream, "{\"ok\":true}");
        }
        ("POST", "/api/run/ko") => {
            let excl = query.get("exclude").cloned().unwrap_or_else(|| "v0,v3,v6,v12".into());
            let games = query.get("games").and_then(|s| s.parse().ok()).unwrap_or(20).max(2);
            let ms = query.get("ms").and_then(|s| s.parse().ok()).unwrap_or(50).max(5);
            let workers = query.get("workers").and_then(|s| s.parse().ok()).unwrap_or_else(default_workers);
            let bd = Arc::clone(&base_dir);
            let res = start_task(&state, &stop_flag, format!("隨機淘汰賽（{} 局, {}ms）", games, ms), "淘汰賽", move |st, sf| {
                let st_l = Arc::clone(&st);
                let mut cb = |line: String| {
                    let mut s = st_l.lock().unwrap();
                    if line.contains("總冠軍") {
                        s.push_event("淘汰賽", "淘汰賽冠軍出爐".into(), line.trim().to_string());
                    }
                    s.push_log(line);
                };
                run_knockout_cb(&bd, &excl, games, ms, workers, false, false, false, &sf, &mut cb);
                if !sf.load(Ordering::SeqCst) {
                    let _ = compute_atp_json(&bd, 12, false);
                    let mut s = st.lock().unwrap();
                    s.push_log("✓ ATP 滾動積分已自動結算並更新 ATP排名榜.md".into());
                    s.push_event("淘汰賽", "ATP 積分自動結算".into(), "淘汰賽完賽後已自動更新".into());
                }
            });
            match res {
                Ok(()) => send_json(&mut stream, "{\"ok\":true}"),
                Err(e) => send_json(&mut stream, &format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape(&e))),
            }
        }
        ("POST", "/api/run/match") => {
            let a1 = query.get("a1").cloned().unwrap_or_else(|| "v15".into());
            let a2 = query.get("a2").cloned().unwrap_or_else(|| "v13".into());
            let games = query.get("games").and_then(|s| s.parse().ok()).unwrap_or(20).max(1);
            let ms = query.get("ms").and_then(|s| s.parse().ok()).unwrap_or(50).max(5);
            let workers = default_workers();
            let bd = Arc::clone(&base_dir);
            let res = start_task(&state, &stop_flag, format!("單挑 {} vs {}（{} 局）", a1, a2, games), "對戰", move |st, _sf| {
                let (Some((_, e1)), Some((_, e2))) = (find_ai(&a1), find_ai(&a2)) else {
                    st.lock().unwrap().push_log("找不到指定的 AI".into());
                    return;
                };
                let cmd1 = AiCmd::from_entry(&bd, e1, ms, None, None);
                let cmd2 = AiCmd::from_entry(&bd, e2, ms, None, None);
                let t0 = Instant::now();
                let outcomes = play_series(&cmd1, &cmd2, games, workers, true);
                let (w1, w2, d) = count_wld(&outcomes);
                let dec = w1 + w2;
                let wr1 = if dec > 0 { w1 as f64 / dec as f64 * 100.0 } else { 50.0 };
                let mut all_replays = vec![format!("=== Geister 對戰棋譜：{} vs {} ({} 場, {}ms/步) ===\n", e1.name, e2.name, games, ms)];
                for (gi, o) in outcomes.iter().enumerate() {
                    let g = gi + 1;
                    let swap = g % 2 == 0;
                    let p1_l = if swap { e2.name } else { e1.name };
                    let p2_l = if swap { e1.name } else { e2.name };
                    let wl = match o.winner { 0 => "和局", 1 => e1.name, _ => e2.name };
                    all_replays.push(format!("\n--- Game {}/{} | P1={} vs P2={} | Winner={} ({}, {}步) ---", g, games, p1_l, p2_l, wl, o.reason, o.plies));
                    all_replays.extend(o.record.iter().cloned());
                }
                let rpath = bd.join("棋譜紀錄").join(format!("match_{}.txt", timestamp_tag()));
                let _ = fs::create_dir_all(bd.join("棋譜紀錄"));
                let _ = fs::write(&rpath, all_replays.join("\n") + "\n");
                let summary = format!("{} {}W - {} {}W - {}D (勝率 {:.1}%, 耗時 {:.1}s)", e1.key, w1, e2.key, w2, d, wr1, t0.elapsed().as_secs_f64());
                let mut s = st.lock().unwrap();
                s.push_log(summary.clone());
                s.push_log(format!("棋譜已存至：{}", rpath.file_name().unwrap_or_default().to_string_lossy()));
                s.push_event("對戰", format!("{} vs {}", e1.key, e2.key), summary);
            });
            match res {
                Ok(()) => send_json(&mut stream, "{\"ok\":true}"),
                Err(e) => send_json(&mut stream, &format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape(&e))),
            }
        }
        ("POST", "/api/run/evolve") => {
            let key = query.get("ai").cloned().unwrap_or_else(|| "v15".into());
            let gens = query.get("gens").and_then(|s| s.parse().ok()).unwrap_or(6).max(1);
            let cands = query.get("cands").and_then(|s| s.parse().ok()).unwrap_or(3).max(1);
            let games = query.get("games").and_then(|s| s.parse().ok()).unwrap_or(20).max(2);
            let ms = query.get("ms").and_then(|s| s.parse().ok()).unwrap_or(50).max(5);
            let workers = default_workers();
            let bd = Arc::clone(&base_dir);
            let res = start_task(&state, &stop_flag, format!("自我進化 {}（{} 代）", key, gens), "進化", move |st, sf| {
                let Some(spec) = find_evolvable(&key) else {
                    st.lock().unwrap().push_log("不支援此 AI 進化".into());
                    return;
                };
                let st_l = Arc::clone(&st);
                let mut cb = |line: String| {
                    let mut s = st_l.lock().unwrap();
                    if line.contains("晉升") || line.contains("完成") {
                        s.push_event("進化", format!("{} 自我進化", spec.key), line.trim().to_string());
                    }
                    s.push_log(line);
                };
                run_self_evolution_cb(&bd, spec, gens, cands, games, ms, workers, &sf, &mut cb);
            });
            match res {
                Ok(()) => send_json(&mut stream, "{\"ok\":true}"),
                Err(e) => send_json(&mut stream, &format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape(&e))),
            }
        }
        ("POST", "/api/run/finetune") => {
            let key = query.get("ai").cloned().unwrap_or_else(|| "v15".into());
            let rounds = query.get("rounds").and_then(|s| s.parse().ok()).unwrap_or(2).max(1);
            let games = query.get("games").and_then(|s| s.parse().ok()).unwrap_or(16).max(2);
            let ms = query.get("ms").and_then(|s| s.parse().ok()).unwrap_or(50).max(5);
            let workers = default_workers();
            let bd = Arc::clone(&base_dir);
            let res = start_task(&state, &stop_flag, format!("微調進化 {}（{} 輪）", key, rounds), "進化", move |st, sf| {
                let Some(spec) = find_evolvable(&key) else {
                    st.lock().unwrap().push_log("不支援此 AI 微調".into());
                    return;
                };
                let st_l = Arc::clone(&st);
                let mut cb = |line: String| {
                    let mut s = st_l.lock().unwrap();
                    if line.contains("[UP]") || line.contains("完成") {
                        s.push_event("進化", format!("{} 微調進化", spec.key), line.trim().to_string());
                    }
                    s.push_log(line);
                };
                run_fine_tune_cb(&bd, spec, rounds, games, ms, workers, &sf, &mut cb);
            });
            match res {
                Ok(()) => send_json(&mut stream, "{\"ok\":true}"),
                Err(e) => send_json(&mut stream, &format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape(&e))),
            }
        }
        ("POST", "/api/run/coevolve") => {
            let ka = query.get("a").cloned().unwrap_or_else(|| "v15".into());
            let kb = query.get("b").cloned().unwrap_or_else(|| "v16".into());
            let rounds = query.get("rounds").and_then(|s| s.parse().ok()).unwrap_or(6).max(1);
            let cands = query.get("cands").and_then(|s| s.parse().ok()).unwrap_or(3).max(1);
            let games = query.get("games").and_then(|s| s.parse().ok()).unwrap_or(20).max(2);
            let ms = query.get("ms").and_then(|s| s.parse().ok()).unwrap_or(50).max(5);
            let workers = default_workers();
            let bd = Arc::clone(&base_dir);
            let res = start_task(&state, &stop_flag, format!("共同進化 {} ↔ {}（{} 輪）", ka, kb, rounds), "進化", move |st, sf| {
                let (Some(sa), Some(sb)) = (find_evolvable(&ka), find_evolvable(&kb)) else {
                    st.lock().unwrap().push_log("不支援的 AI 組合".into());
                    return;
                };
                let st_l = Arc::clone(&st);
                let mut cb = |line: String| {
                    let mut s = st_l.lock().unwrap();
                    if line.contains("升級成功") || line.contains("完成") {
                        s.push_event("進化", format!("{}↔{} 共同進化", sa.key, sb.key), line.trim().to_string());
                    }
                    s.push_log(line);
                };
                run_co_evolution_cb(&bd, sa, sb, rounds, cands, games, ms, workers, &sf, &mut cb);
            });
            match res {
                Ok(()) => send_json(&mut stream, "{\"ok\":true}"),
                Err(e) => send_json(&mut stream, &format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape(&e))),
            }
        }
        _ => {
            send_response(&mut stream, "404 Not Found", "text/plain", b"Not Found");
        }
    }
}

fn open_app_window(url: &str) {
    let chrome = Path::new("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
    if chrome.exists() {
        let _ = std::process::Command::new(chrome)
            .arg(format!("--app={}", url))
            .arg("--window-size=1360,820")
            .spawn();
        return;
    }
    let _ = std::process::Command::new("open").arg(url).spawn();
}

pub fn run_gui(base_dir: &Path, port: u16, open_browser: bool) {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
        .expect("無法綁定本地通訊埠");
    let local_port = listener.local_addr().unwrap().port();
    let url = format!("http://127.0.0.1:{}/", local_port);
    println!("Geister Hub GUI 已啟動：{}", url);

    let state = Arc::new(Mutex::new(SharedState {
        running: false,
        task_name: String::new(),
        logs: vec!["歡迎使用 Geister Hub 桌面工作台。".into()],
        events: vec![(
            "系統".into(),
            "工作台就緒".into(),
            format!("目錄：{}", base_dir.display()),
        )],
        last_error: String::new(),
    }));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let bd = Arc::new(base_dir.to_path_buf());

    if open_browser {
        open_app_window(&url);
    }

    for incoming in listener.incoming() {
        if let Ok(stream) = incoming {
            let bd_c = Arc::clone(&bd);
            let st_c = Arc::clone(&state);
            let sf_c = Arc::clone(&stop_flag);
            thread::spawn(move || handle_client(stream, bd_c, st_c, sf_c));
        }
    }
}
