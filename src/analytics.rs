//! Native Rust Replay Analytics & Round-Robin League Runner.

use crate::arena::{count_wld, play_game, play_series, GameOutcome};
use crate::evolve::{timestamp_human, timestamp_tag};
use crate::roster::{AiCmd, ROSTER};
use crate::web::json_escape;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub fn compute_analytics_json(base_dir: &Path) -> String {
    let replay_dir = base_dir.join("棋譜紀錄");
    let mut files: Vec<_> = fs::read_dir(&replay_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt"))
        .collect();
    files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));

    let mut total_games = 0usize;
    let mut reasons: HashMap<String, usize> = HashMap::new();
    let mut setup_wl: HashMap<String, (usize, usize)> = HashMap::new();
    let mut first_moves: HashMap<String, usize> = HashMap::new();

    for path in files.iter().take(40) {
        let Ok(text) = fs::read_to_string(path) else { continue };
        let mut cur_winner = 0u8; // 0=draw/unknown, 1=P1, 2=P2
        let mut p1_set = String::new();
        let mut p2_set = String::new();
        let mut got_ply1 = false;

        for raw in text.lines() {
            let s = raw.trim();
            if s.starts_with("--- Game ") || s.starts_with("--- [加賽 ") {
                total_games += 1;
                cur_winner = 0;
                p1_set.clear();
                p2_set.clear();
                got_ply1 = false;
                if let Some(win_part) = s.trim_end_matches('-').trim().split("Winner=").nth(1) {
                    if win_part.starts_with("和局") {
                        cur_winner = 0;
                    } else if let Some(p1_part) = s.split("P1=").nth(1) {
                        let p1_name = p1_part.split(" vs ").next().unwrap_or("").trim();
                        let win_name = win_part.rsplit_once(" (").map(|x| x.0).unwrap_or(win_part).trim();
                        cur_winner = if win_name == p1_name { 1 } else { 2 };
                    }
                    if let Some((_, paren)) = win_part.rsplit_once('(') {
                        let reason = paren.split(',').next().unwrap_or("").trim().trim_end_matches(')');
                        if !reason.is_empty() {
                            *reasons.entry(reason.to_string()).or_insert(0) += 1;
                        }
                    }
                }
            } else if s.starts_with("SET P1(red)=") {
                for part in s.split('|') {
                    let p = part.trim();
                    if let Some(v) = p.strip_prefix("SET P1(red)=") {
                        p1_set = v.trim().to_string();
                    } else if let Some(v) = p.strip_prefix("P2(red)=") {
                        p2_set = v.trim().to_string();
                    }
                }
                if cur_winner == 1 || cur_winner == 2 {
                    if !p1_set.is_empty() {
                        let e = setup_wl.entry(p1_set.clone()).or_insert((0, 0));
                        if cur_winner == 1 { e.0 += 1; } else { e.1 += 1; }
                    }
                    if !p2_set.is_empty() {
                        let e = setup_wl.entry(p2_set.clone()).or_insert((0, 0));
                        if cur_winner == 2 { e.0 += 1; } else { e.1 += 1; }
                    }
                }
            } else if !got_ply1 && s.starts_with("Ply 1: P1 ") {
                got_ply1 = true;
                let mv = s["Ply 1: P1 ".len()..].split_whitespace().next().unwrap_or("");
                if !mv.is_empty() {
                    *first_moves.entry(mv.to_string()).or_insert(0) += 1;
                }
            }
        }
    }

    let mut r_vec: Vec<_> = reasons.into_iter().collect();
    r_vec.sort_by(|a, b| b.1.cmp(&a.1));
    let r_json: Vec<String> = r_vec
        .iter()
        .map(|(k, v)| format!("{{\"reason\":\"{}\",\"count\":{}}}", json_escape(k), v))
        .collect();

    let mut s_vec: Vec<_> = setup_wl
        .into_iter()
        .filter(|(_, (w, l))| w + l >= 5)
        .collect();
    s_vec.sort_by(|a, b| {
        let ra = a.1 .0 as f64 / (a.1 .0 + a.1 .1) as f64;
        let rb = b.1 .0 as f64 / (b.1 .0 + b.1 .1) as f64;
        rb.partial_cmp(&ra).unwrap_or(std::cmp::Ordering::Equal)
    });
    let s_json: Vec<String> = s_vec
        .iter()
        .take(12)
        .map(|(k, (w, l))| {
            let wr = (*w as f64 / (*w + *l) as f64) * 100.0;
            format!(
                "{{\"setup\":\"{}\",\"w\":{},\"l\":{},\"wr\":{:.1}}}",
                json_escape(k), w, l, wr
            )
        })
        .collect();

    let mut m_vec: Vec<_> = first_moves.into_iter().collect();
    m_vec.sort_by(|a, b| b.1.cmp(&a.1));
    let m_json: Vec<String> = m_vec
        .iter()
        .take(10)
        .map(|(k, v)| format!("{{\"move\":\"{}\",\"count\":{}}}", json_escape(k), v))
        .collect();

    format!(
        "{{\"files\":{},\"totalGames\":{},\"reasons\":[{}],\"setups\":[{}],\"firstMoves\":[{}]}}",
        files.len().min(40),
        total_games,
        r_json.join(","),
        s_json.join(","),
        m_json.join(",")
    )
}

/// Scans ALL replays in `棋譜紀錄/` and builds a live auto-updating opening book
/// ranked by decisive win rate of `(setup, ply1_move)` (P1 opening), saving `開局庫/live_opening_book.json`.
pub fn compute_live_opening_book_json(base_dir: &Path) -> String {
    let replay_dir = base_dir.join("棋譜紀錄");
    let mut files: Vec<_> = fs::read_dir(&replay_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt"))
        .collect();
    files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));

    // (setup, ply1_move) -> (wins, losses, draws, total_plies, esc_w, blue_w, red_w)
    let mut stats: HashMap<(String, String), (usize, usize, usize, usize, usize, usize, usize)> = HashMap::new();
    let mut total_games = 0usize;

    for path in &files {
        let Ok(text) = fs::read_to_string(path) else { continue };
        let mut cur_winner = 0u8;
        let mut cur_reason = String::new();
        let mut cur_plies = 0usize;
        let mut p1_set = String::new();
        let mut p1_mv = String::new();

        let flush = |stats: &mut HashMap<(String, String), (usize, usize, usize, usize, usize, usize, usize)>,
                     p1_set: &str, p1_mv: &str, w: u8, rsn: &str, pl: usize| {
            if p1_set.len() == 4 && !p1_mv.is_empty() {
                let e = stats.entry((p1_set.to_string(), p1_mv.to_string())).or_default();
                e.3 += pl;
                match w {
                    1 => {
                        e.0 += 1;
                        if rsn.contains("ChessEscape") { e.4 += 1; }
                        else if rsn.contains("NoBlueGhost") { e.5 += 1; }
                        else if rsn.contains("NoRedGhost") { e.6 += 1; }
                    }
                    2 => e.1 += 1,
                    _ => e.2 += 1,
                }
            }
        };

        for raw in text.lines() {
            let s = raw.trim();
            if s.starts_with("--- Game ") || s.starts_with("--- [加賽 ") {
                flush(&mut stats, &p1_set, &p1_mv, cur_winner, &cur_reason, cur_plies);
                total_games += 1;
                cur_winner = 0;
                cur_reason.clear();
                cur_plies = 0;
                p1_set.clear();
                p1_mv.clear();
                if let Some(win_part) = s.trim_end_matches('-').trim().split("Winner=").nth(1) {
                    if win_part.starts_with("和局") {
                        cur_winner = 0;
                    } else if let Some(p1_part) = s.split("P1=").nth(1) {
                        let p1_name = p1_part.split(" vs ").next().unwrap_or("").trim();
                        let win_name = win_part.rsplit_once(" (").map(|x| x.0).unwrap_or(win_part).trim();
                        cur_winner = if win_name == p1_name { 1 } else { 2 };
                    }
                    if let Some((_, paren)) = win_part.rsplit_once('(') {
                        let inner = paren.trim().trim_end_matches(')');
                        let mut parts = inner.split(',');
                        cur_reason = parts.next().unwrap_or("").trim().to_string();
                        if let Some(pl_s) = parts.next() {
                            cur_plies = pl_s.trim().trim_end_matches("步").parse().unwrap_or(0);
                        }
                    }
                }
            } else if s.starts_with("SET P1(red)=") {
                if let Some(first) = s.split('|').next() {
                    if let Some(v) = first.trim().strip_prefix("SET P1(red)=") {
                        p1_set = v.trim().to_string();
                    }
                }
            } else if p1_mv.is_empty() && s.starts_with("Ply 1: P1 ") {
                p1_mv = s["Ply 1: P1 ".len()..].split_whitespace().next().unwrap_or("").to_string();
            }
        }
        flush(&mut stats, &p1_set, &p1_mv, cur_winner, &cur_reason, cur_plies);
    }

    let mut rows: Vec<_> = stats
        .into_iter()
        .filter(|(_, v)| v.0 + v.1 >= 10)
        .collect();
    rows.sort_by(|a, b| {
        let ra = a.1 .0 as f64 / (a.1 .0 + a.1 .1) as f64;
        let rb = b.1 .0 as f64 / (b.1 .0 + b.1 .1) as f64;
        rb.partial_cmp(&ra)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| (b.1 .0 + b.1 .1).cmp(&(a.1 .0 + a.1 .1)))
    });

    let entries_json: Vec<String> = rows
        .iter()
        .take(12)
        .map(|((setup, mv), (w, l, d, tot_pl, esc, bw, rw))| {
            let dec = w + l;
            let games = w + l + d;
            let wr = if dec > 0 { *w as f64 / dec as f64 * 100.0 } else { 0.0 };
            let avg_pl = if games > 0 { *tot_pl as f64 / games as f64 } else { 0.0 };
            format!(
                "{{\"setup\":\"{}\",\"ply1_move\":\"{}\",\"w\":{},\"l\":{},\"d\":{},\"win_rate\":{:.2},\"avg_plies\":{:.1},\"esc\":{},\"blue\":{},\"red\":{}}}",
                json_escape(setup), json_escape(mv), w, l, d, wr, avg_pl, esc, bw, rw
            )
        })
        .collect();

    let json = format!(
        "{{\"updated_at\":\"{}\",\"files\":{},\"total_games\":{},\"entries\":[{}]}}",
        timestamp_human(),
        files.len(),
        total_games,
        entries_json.join(",")
    );
    let book_dir = base_dir.join("開局庫");
    let _ = fs::create_dir_all(&book_dir);
    let _ = fs::write(book_dir.join("live_opening_book.json"), &json);
    json
}

pub fn run_league_cb(
    base_dir: &Path,
    exclude_csv: &str,
    games_per_pair: usize,
    time_ms: u32,
    workers: usize,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
) {
    let mut excluded: HashSet<String> = exclude_csv
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    excluded.insert("uct".into());
    excluded.insert("random".into());

    let mut participants = Vec::new();
    for (idx, e) in ROSTER.iter().enumerate() {
        if excluded.contains(e.key) {
            continue;
        }
        if base_dir.join(e.rel_bin).exists() {
            participants.push(idx);
        }
    }
    if participants.len() < 2 {
        cb("參賽 AI 不足 2 個！".into());
        return;
    }

    let mut rng = crate::rng::Rng::from_entropy();
    rng.shuffle(&mut participants);

    let t0 = Instant::now();
    let total_pairs = participants.len() * (participants.len() - 1) / 2;
    let mut header_logs = vec![
        "=== Geister 巡迴循環聯賽 ===".to_string(),
        format!("時間: {} | 參賽: {} 位 | 每組 {} 局 | {}ms/步", timestamp_human(), participants.len(), games_per_pair, time_ms),
    ];
    for l in &header_logs {
        cb(l.clone());
    }

    let mut stats: HashMap<usize, (usize, usize, usize)> = HashMap::new(); // (w, l, d)
    for &i in &participants {
        stats.insert(i, (0, 0, 0));
    }

    let mut replays = Vec::new();
    let mut done_pairs = 0usize;

    for a_i in 0..participants.len() {
        for b_i in (a_i + 1)..participants.len() {
            if stop.load(Ordering::SeqCst) {
                cb("⏹ 已手動停止巡迴聯賽。".into());
                return;
            }
            let i1 = participants[a_i];
            let i2 = participants[b_i];
            let e1 = &ROSTER[i1];
            let e2 = &ROSTER[i2];
            let cmd1 = AiCmd::from_entry(base_dir, e1, time_ms, None, None);
            let cmd2 = AiCmd::from_entry(base_dir, e2, time_ms, None, None);
            let out = play_series(&cmd1, &cmd2, games_per_pair, workers, true);
            let (w1, w2, d) = count_wld(&out);
            let s1 = stats.entry(i1).or_default();
            s1.0 += w1; s1.1 += w2; s1.2 += d;
            let s2 = stats.entry(i2).or_default();
            s2.0 += w2; s2.1 += w1; s2.2 += d;
            done_pairs += 1;

            let line = format!("[{}/{}] {} vs {} -> {}W - {}L - {}D", done_pairs, total_pairs, e1.key, e2.key, w1, w2, d);
            cb(line.clone());
            header_logs.push(line);
            replays.push(format!("\n=== {} vs {} ({} 場) ===", e1.name, e2.name, games_per_pair));
            for (gi, o) in out.iter().enumerate() {
                let g = gi + 1;
                let swap = g % 2 == 0;
                let p1_l = if swap { e2.name } else { e1.name };
                let p2_l = if swap { e1.name } else { e2.name };
                let wl = match o.winner { 0 => "和局", 1 => e1.name, _ => e2.name };
                replays.push(format!("\n--- Game {}/{} | P1={} vs P2={} | Winner={} ({}, {}步) ---", g, games_per_pair, p1_l, p2_l, wl, o.reason, o.plies));
                replays.extend(o.record.iter().cloned());
            }
        }
    }

    let mut ranked: Vec<_> = stats.into_iter().collect();
    ranked.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then_with(|| a.1 .1.cmp(&b.1 .1)));

    header_logs.push("\n--- 總戰績排行榜 ---".into());
    for (rk, (idx, (w, l, d))) in ranked.iter().enumerate() {
        let dec = w + l;
        let wr = if dec > 0 { *w as f64 / dec as f64 * 100.0 } else { 0.0 };
        let line = format!("{}. {} | {}W - {}L - {}D ({:.1}%)", rk + 1, ROSTER[*idx].name, w, l, d, wr);
        cb(line.clone());
        header_logs.push(line);
    }

    let champ = &ROSTER[ranked[0].0];
    let done = format!("\n🏆 聯賽總冠軍：{}（耗時 {:.1}s）", champ.name, t0.elapsed().as_secs_f64());
    cb(done.clone());
    header_logs.push(done);

    let rdir = base_dir.join("棋譜紀錄");
    let _ = fs::create_dir_all(&rdir);
    let out_path = rdir.join(format!("league_{}.txt", timestamp_tag()));
    let mut full = header_logs.join("\n");
    full.push_str("\n\n=== 逐局完整棋譜 ===\n");
    full.push_str(&replays.join("\n"));
    full.push('\n');
    let _ = fs::write(&out_path, full);
    cb(format!("完整聯賽棋譜已儲存至：{}", out_path.display()));
}

/// Swiss-System Official Tournament Simulator:
/// 4/5 rounds, odd count auto-adds `random`, 200-ply draw, 3/1/0 points per win/draw/loss.
pub fn run_swiss_cb(
    base_dir: &Path,
    exclude_csv: &str,
    rounds: usize,
    games_per_match: usize,
    time_ms: u32,
    workers: usize,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
) {
    let mut excluded: HashSet<String> = exclude_csv
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    excluded.insert("uct".into());
    excluded.insert("random".into());

    let mut participants = Vec::new();
    for (idx, e) in ROSTER.iter().enumerate() {
        if excluded.contains(e.key) {
            continue;
        }
        if base_dir.join(e.rel_bin).exists() {
            participants.push(idx);
        }
    }
    if participants.len() < 2 {
        cb("參賽 AI 不足 2 個！".into());
        return;
    }

    // 奇數人數自動補 1 隻 random agent
    let mut added_random = false;
    if participants.len() % 2 == 1 {
        if let Some((ridx, re)) = ROSTER.iter().enumerate().find(|(_, e)| e.is_random) {
            if base_dir.join(re.rel_bin).exists() {
                participants.push(ridx);
                added_random = true;
            }
        }
    }

    let mut rng = crate::rng::Rng::from_entropy();
    rng.shuffle(&mut participants);

    let t0 = Instant::now();
    let mut header_logs = vec![
        "=== Geister 瑞士制正式模擬賽 ===".to_string(),
        format!(
            "時間: {} | 參賽: {} 位{} | {} 輪 | 每輪 {} 局 | {}ms/步 | 和局 200 步 | 積分 3/1/0",
            timestamp_human(),
            participants.len(),
            if added_random { "（奇數自動補 random）" } else { "" },
            rounds,
            games_per_match,
            time_ms
        ),
    ];
    for l in &header_logs {
        cb(l.clone());
    }

    let mut pts: HashMap<usize, u32> = HashMap::new();
    let mut wld: HashMap<usize, (usize, usize, usize)> = HashMap::new();
    let mut played_pairs: HashSet<(usize, usize)> = HashSet::new();
    for &i in &participants {
        pts.insert(i, 0);
        wld.insert(i, (0, 0, 0));
    }

    let mut replays = Vec::new();

    for r in 1..=rounds {
        if stop.load(Ordering::SeqCst) {
            cb("⏹ 已手動停止瑞士制模擬賽。".into());
            return;
        }
        // Shuffle first so tied players (including all of Round 1) are paired randomly;
        // stable sort preserves random order inside each equal-point group.
        let mut order = participants.clone();
        rng.shuffle(&mut order);
        order.sort_by(|a, b| {
            let pa = pts[a];
            let pb = pts[b];
            let wa = wld[a];
            let wb = wld[b];
            pb.cmp(&pa).then_with(|| wb.0.cmp(&wa.0)).then_with(|| wa.1.cmp(&wb.1))
        });

        // Greedy Swiss pairing avoiding rematches when possible
        let mut paired = vec![false; order.len()];
        let mut pairs = Vec::new();
        for i in 0..order.len() {
            if paired[i] { continue; }
            let a = order[i];
            let mut pick = None;
            for j in (i + 1)..order.len() {
                if paired[j] { continue; }
                let b = order[j];
                let key = (a.min(b), a.max(b));
                if !played_pairs.contains(&key) {
                    pick = Some(j);
                    break;
                }
            }
            if pick.is_none() {
                for j in (i + 1)..order.len() {
                    if !paired[j] {
                        pick = Some(j);
                        break;
                    }
                }
            }
            if let Some(j) = pick {
                paired[i] = true;
                paired[j] = true;
                let b = order[j];
                played_pairs.insert((a.min(b), a.max(b)));
                pairs.push((a, b));
            }
        }

        let rh = format!("\n--- 第 {}/{} 輪（瑞士制對陣）---", r, rounds);
        cb(rh.clone());
        header_logs.push(rh);

        // Flatten all pairings × games in this round into a single shared queue
        // so all CPU cores stay busy instead of waiting on a single slow game per pairing.
        let cmds: Vec<(AiCmd, AiCmd)> = pairs
            .iter()
            .map(|&(i1, i2)| {
                (
                    AiCmd::from_entry(base_dir, &ROSTER[i1], time_ms, None, None),
                    AiCmd::from_entry(base_dir, &ROSTER[i2], time_ms, None, None),
                )
            })
            .collect();
        let total_jobs = pairs.len() * games_per_match;
        let jobs: Vec<(usize, usize, bool)> = (0..pairs.len())
            .flat_map(|pi| (0..games_per_match).map(move |gi| (pi, gi, gi % 2 == 1)))
            .collect();
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let slots: Vec<std::sync::Mutex<Option<GameOutcome>>> =
            (0..total_jobs).map(|_| std::sync::Mutex::new(None)).collect();
        let n_threads = workers.max(1).min(total_jobs.max(1));

        std::thread::scope(|scope| {
            for _ in 0..n_threads {
                scope.spawn(|| loop {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let ji = next_idx.fetch_add(1, Ordering::Relaxed);
                    if ji >= total_jobs {
                        break;
                    }
                    let (pi, _gi, swap) = jobs[ji];
                    let out = play_game(&cmds[pi].0, &cmds[pi].1, 200, swap, true);
                    *slots[ji].lock().unwrap() = Some(out);
                });
            }
        });

        if stop.load(Ordering::SeqCst) {
            cb("⏹ 已手動停止瑞士制模擬賽。".into());
            return;
        }

        for (pi, &(i1, i2)) in pairs.iter().enumerate() {
            let e1 = &ROSTER[i1];
            let e2 = &ROSTER[i2];
            let base_j = pi * games_per_match;
            let out: Vec<GameOutcome> = (0..games_per_match)
                .filter_map(|gi| slots[base_j + gi].lock().unwrap().take())
                .collect();
            let (w1, w2, d) = count_wld(&out);

            *pts.entry(i1).or_insert(0) += (w1 * 3 + d) as u32;
            *pts.entry(i2).or_insert(0) += (w2 * 3 + d) as u32;
            { let s = wld.entry(i1).or_default(); s.0 += w1; s.1 += w2; s.2 += d; }
            { let s = wld.entry(i2).or_default(); s.0 += w2; s.1 += w1; s.2 += d; }

            let line = format!(
                "  {:<10} vs {:<10} -> {}W-{}L-{}D (+{}/+{} 分)",
                e1.key, e2.key, w1, w2, d, w1 * 3 + d, w2 * 3 + d
            );
            cb(line.clone());
            header_logs.push(line);

            replays.push(format!("\n=== [Swiss R{}] {} vs {} ({} 場) ===", r, e1.name, e2.name, games_per_match));
            for (gi, o) in out.iter().enumerate() {
                let g = gi + 1;
                let swap = g % 2 == 0;
                let p1_l = if swap { e2.name } else { e1.name };
                let p2_l = if swap { e1.name } else { e2.name };
                let wl = match o.winner { 0 => "和局", 1 => e1.name, _ => e2.name };
                replays.push(format!(
                    "\n--- Game {}/{} | P1={} vs P2={} | Winner={} ({}, {}步) ---",
                    g, games_per_match, p1_l, p2_l, wl, o.reason, o.plies
                ));
                replays.extend(o.record.iter().cloned());
            }
        }
    }

    let mut ranked: Vec<_> = participants.into_iter().collect();
    ranked.sort_by(|a, b| {
        pts[b].cmp(&pts[a])
            .then_with(|| wld[b].0.cmp(&wld[a].0))
            .then_with(|| wld[a].1.cmp(&wld[b].1))
    });

    header_logs.push("\n--- 瑞士制最終積分榜（3/1/0）---".into());
    for (rk, idx) in ranked.iter().enumerate() {
        let (w, l, d) = wld[idx];
        let dec = w + l;
        let wr = if dec > 0 { w as f64 / dec as f64 * 100.0 } else { 0.0 };
        let line = format!(
            "{:2}. {:<11} | {:3} 分 | {}W-{}L-{}D ({:.1}%)",
            rk + 1, ROSTER[*idx].key, pts[idx], w, l, d, wr
        );
        cb(line.clone());
        header_logs.push(line);
    }

    let champ = &ROSTER[ranked[0]];
    let done = format!("\n🏆 瑞士制總冠軍：{}（{} 分，耗時 {:.1}s）", champ.name, pts[&ranked[0]], t0.elapsed().as_secs_f64());
    cb(done.clone());
    header_logs.push(done);

    let rdir = base_dir.join("棋譜紀錄");
    let _ = fs::create_dir_all(&rdir);
    let out_path = rdir.join(format!("swiss_{}.txt", timestamp_tag()));
    let mut full = header_logs.join("\n");
    full.push_str("\n\n=== 逐局完整棋譜 ===\n");
    full.push_str(&replays.join("\n"));
    full.push('\n');
    let _ = fs::write(&out_path, full);
    cb(format!("完整瑞士制棋譜已儲存至：{}", out_path.display()));
}
