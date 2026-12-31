//! Independent NBA-Style Promotion/Relegation League:
//! - Completely independent state persisted in `nba_league_state.json`
//!   (does NOT mix into ATP rolling points).
//! - Initial seeding uses current ATP ranking (top half -> Div 1 "NBA 本盟", rest -> Div 2 "發展聯盟").
//! - Each Season:
//!   - Div 1 runs East/West Regular Season -> Play-In (#7-#10 if >=10 per conf) -> Bo7 Playoffs -> NBA Finals.
//!   - Div 2 runs single round-robin Regular Season.
//!   - Promotion / Relegation: bottom `promo_n` of Div 1 swap with top `promo_n` of Div 2.
//!   - Season counter increments and state persists automatically for the next season.

use crate::arena::{count_wld, play_series, GameOutcome};
use crate::atp::compute_atp_json;
use crate::evolve::{timestamp_human, timestamp_tag};
use crate::rng::Rng;
use crate::roster::{AiCmd, ROSTER};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

const STATE_FILE: &str = "nba_league_state.json";

#[derive(Clone, Debug)]
pub struct NbaHistoryRow {
    pub season: usize,
    pub champion: String,
    pub runner_up: String,
    pub promoted: Vec<String>,
    pub relegated: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct NbaState {
    pub season: usize,
    pub div1: Vec<String>,
    pub div2: Vec<String>,
    pub history: Vec<NbaHistoryRow>,
}

impl Default for NbaState {
    fn default() -> Self {
        Self {
            season: 1,
            div1: Vec::new(),
            div2: Vec::new(),
            history: Vec::new(),
        }
    }
}

pub fn load_nba_state(base_dir: &Path) -> NbaState {
    let p = base_dir.join(STATE_FILE);
    let Ok(txt) = fs::read_to_string(&p) else {
        return NbaState::default();
    };
    let Ok(v) = serde_json::from_str::<Value>(&txt) else {
        return NbaState::default();
    };
    let read_strs = |k: &str| -> Vec<String> {
        v[k].as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default()
    };
    let history = v["history"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|r| NbaHistoryRow {
                    season: r["season"].as_u64().unwrap_or(0) as usize,
                    champion: r["champion"].as_str().unwrap_or("").to_string(),
                    runner_up: r["runner_up"].as_str().unwrap_or("").to_string(),
                    promoted: r["promoted"]
                        .as_array()
                        .map(|p| p.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                        .unwrap_or_default(),
                    relegated: r["relegated"]
                        .as_array()
                        .map(|p| p.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    NbaState {
        season: v["season"].as_u64().unwrap_or(1).max(1) as usize,
        div1: read_strs("div1"),
        div2: read_strs("div2"),
        history,
    }
}

pub fn save_nba_state(base_dir: &Path, st: &NbaState) {
    let hist: Vec<Value> = st
        .history
        .iter()
        .map(|h| {
            json!({
                "season": h.season,
                "champion": h.champion,
                "runner_up": h.runner_up,
                "promoted": h.promoted,
                "relegated": h.relegated,
            })
        })
        .collect();
    let v = json!({
        "season": st.season,
        "div1": st.div1,
        "div2": st.div2,
        "history": hist,
    });
    if let Ok(s) = serde_json::to_string_pretty(&v) {
        let _ = fs::write(base_dir.join(STATE_FILE), s);
    }
}

/// Seed Div 1 and Div 2 directly from the current ATP ranking (12-event rolling window).
/// Excluded AIs and missing binaries are skipped.
pub fn init_nba_from_atp(base_dir: &Path, exclude_csv: &str) -> NbaState {
    let excluded: HashSet<String> = exclude_csv
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let available: Vec<String> = ROSTER
        .iter()
        .filter(|e| !excluded.contains(&e.key.to_lowercase()))
        .filter(|e| base_dir.join(e.rel_bin).exists())
        .map(|e| e.key.to_string())
        .collect();
    let avail_set: HashSet<String> = available.iter().cloned().collect();

    let atp_str = compute_atp_json(base_dir, 12, false);
    let mut ordered: Vec<String> = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    if let Ok(v) = serde_json::from_str::<Value>(&atp_str) {
        if let Some(rows) = v["rows"].as_array() {
            for r in rows {
                if let Some(k) = r["key"].as_str() {
                    if avail_set.contains(k) && used.insert(k.to_string()) {
                        ordered.push(k.to_string());
                    }
                }
            }
        }
    }
    for k in available {
        if used.insert(k.clone()) {
            ordered.push(k);
        }
    }

    let d1_end = 8.min(ordered.len());
    let d2_end = 24.min(ordered.len());
    let st = NbaState {
        season: 1,
        div1: ordered[..d1_end].to_vec(),
        div2: ordered[d1_end..d2_end].to_vec(),
        history: Vec::new(),
    };
    save_nba_state(base_dir, &st);
    st
}

fn roster_idx_by_key(key: &str) -> Option<usize> {
    ROSTER.iter().position(|e| e.key.eq_ignore_ascii_case(key))
}

fn record_games(
    records: &mut Vec<String>,
    header: &str,
    n1: &str,
    n2: &str,
    outs: &[GameOutcome],
) {
    records.push(format!("\n=== {} ({} 場) ===\n", header, outs.len()));
    for (gi, g) in outs.iter().enumerate() {
        let (p1, p2) = if gi % 2 == 0 { (n1, n2) } else { (n2, n1) };
        let wname = match g.winner {
            1 => n1,
            2 => n2,
            _ => "和局",
        };
        records.push(format!(
            "--- Game {}/{} | P1={} vs P2={} | Winner={} ({}, {}步) ---",
            gi + 1,
            outs.len(),
            p1,
            p2,
            wname,
            g.reason,
            g.plies
        ));
        records.extend(g.record.iter().cloned());
    }
}

#[allow(clippy::too_many_arguments)]
fn play_nba_series(
    base_dir: &Path,
    records: &mut Vec<String>,
    label: &str,
    a_idx: usize,
    b_idx: usize,
    need_wins: usize,
    games_per_match: usize,
    time_ms: u32,
    workers: usize,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
) -> (usize, usize, usize, usize) {
    let ea = &ROSTER[a_idx];
    let eb = &ROSTER[b_idx];
    let cmd_a = AiCmd::from_entry(base_dir, ea, time_ms, None, None);
    let cmd_b = AiCmd::from_entry(base_dir, eb, time_ms, None, None);
    let (mut wa, mut wb) = (0usize, 0usize);
    let mut game_no = 0usize;
    let mut game_scores = Vec::new();

    while wa < need_wins && wb < need_wins && !stop.load(Ordering::SeqCst) {
        game_no += 1;
        let mut outs = play_series(&cmd_a, &cmd_b, games_per_match, workers, true);
        let (mut gw1, mut gw2, mut gd) = count_wld(&outs);
        let mut ot = 0usize;
        while gw1 == gw2 && !stop.load(Ordering::SeqCst) {
            ot += 1;
            let extra = play_series(&cmd_a, &cmd_b, 2, workers, true);
            let (ew1, ew2, ed) = count_wld(&extra);
            gw1 += ew1;
            gw2 += ew2;
            gd += ed;
            outs.extend(extra);
            if ot >= 5 && gw1 == gw2 {
                gw1 += 1;
            }
        }
        let tag = if ot > 0 {
            format!("G{}:{}-{}(+{}OT)", game_no, gw1, gw2, ot)
        } else {
            format!("G{}:{}-{}", game_no, gw1, gw2)
        };
        game_scores.push(tag);
        let hdr = format!("[{} G{}] {} vs {} (和:{})", label, game_no, ea.key, eb.key, gd);
        record_games(records, &hdr, ea.name, eb.name, &outs);
        if gw1 > gw2 {
            wa += 1;
        } else {
            wb += 1;
        }
    }

    let (win_i, lose_i) = if wa >= wb { (a_idx, b_idx) } else { (b_idx, a_idx) };
    let line = format!(
        "  [{}] {:10} vs {:10} -> {} - {} | 晉級: {:10} [{}]",
        label,
        ea.key,
        eb.key,
        wa,
        wb,
        ROSTER[win_i].key,
        game_scores.join(", ")
    );
    cb(line);
    (win_i, lose_i, wa, wb)
}

#[allow(clippy::too_many_arguments)]
fn run_round_robin(
    base_dir: &Path,
    records: &mut Vec<String>,
    label: &str,
    teams: &[usize],
    reg_games: usize,
    time_ms: u32,
    workers: usize,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
    summary: &mut Vec<String>,
) -> Option<Vec<(usize, usize, usize, usize)>> {
    let mut standings: Vec<(usize, usize, usize, usize)> = teams.iter().map(|&i| (i, 0, 0, 0)).collect();
    let title = format!("\n--- {} ({} 隊) ---", label, teams.len());
    cb(title.clone());
    summary.push(title);

    for i in 0..teams.len() {
        for j in (i + 1)..teams.len() {
            if stop.load(Ordering::SeqCst) {
                return None;
            }
            let a = teams[i];
            let b = teams[j];
            let cmd_a = AiCmd::from_entry(base_dir, &ROSTER[a], time_ms, None, None);
            let cmd_b = AiCmd::from_entry(base_dir, &ROSTER[b], time_ms, None, None);
            let outs = play_series(&cmd_a, &cmd_b, reg_games, workers, true);
            let (wa, wb, d) = count_wld(&outs);
            standings[i].1 += wa;
            standings[i].2 += wb;
            standings[i].3 += d;
            standings[j].1 += wb;
            standings[j].2 += wa;
            standings[j].3 += d;
            let hdr = format!("{}: {} vs {}", label, ROSTER[a].key, ROSTER[b].key);
            record_games(records, &hdr, ROSTER[a].name, ROSTER[b].name, &outs);
        }
    }

    standings.sort_by(|a, b| {
        let pa = a.1 * 3 + a.3;
        let pb = b.1 * 3 + b.3;
        pb.cmp(&pa).then_with(|| b.1.cmp(&a.1))
    });

    for (rk, (ri, w, l, d)) in standings.iter().enumerate() {
        let dec = w + l;
        let wr = if dec > 0 { *w as f64 / dec as f64 * 100.0 } else { 0.0 };
        let line = format!(
            "  {:>2}. {:10} | {:2}W-{:2}L-{:2}D ({:5.1}%)",
            rk + 1,
            ROSTER[*ri].key,
            w,
            l,
            d,
            wr
        );
        cb(line.clone());
        summary.push(line);
    }
    Some(standings)
}

#[allow(clippy::too_many_arguments)]
pub fn run_nba_season_cb(
    base_dir: &Path,
    exclude_csv: &str,
    reg_games: usize,
    po_games: usize,
    time_ms: u32,
    promo_n: usize,
    workers: usize,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
) {
    let mut state = load_nba_state(base_dir);
    if state.div1.len() < 4 {
        cb("尚無有效升降級名單，自動依目前 ATP 排名初始化分級！".into());
        state = init_nba_from_atp(base_dir, exclude_csv);
    }

    let div1_ids: Vec<usize> = state
        .div1
        .iter()
        .filter_map(|k| roster_idx_by_key(k))
        .filter(|&i| base_dir.join(ROSTER[i].rel_bin).exists())
        .collect();
    let div2_ids: Vec<usize> = state
        .div2
        .iter()
        .filter_map(|k| roster_idx_by_key(k))
        .filter(|&i| base_dir.join(ROSTER[i].rel_bin).exists())
        .collect();

    if div1_ids.len() < 4 {
        cb(format!("Div 1 有效 AI 不足 4 支（目前 {} 支），請先重置分級。", div1_ids.len()));
        return;
    }

    let mut rng = Rng::from_entropy();
    let mut d1_shuffled = div1_ids.clone();
    rng.shuffle(&mut d1_shuffled);
    let mid = d1_shuffled.len() / 2;
    let east = d1_shuffled[..mid].to_vec();
    let west = d1_shuffled[mid..].to_vec();

    let t0 = Instant::now();
    let mut records: Vec<String> = Vec::new();
    let mut summary: Vec<String> = Vec::new();
    let season = state.season;

    let header = format!(
        "=== Geister 獨立 NBA 升降級聯賽 · 第 {} 季 ===\n時間: {} | Div 1 本盟: {} 隊 (東 {} / 西 {}) | Div 2 發展聯盟: {} 隊 | 例行賽 {} 局 | 季後賽每戰 {} 局 | 升降 {} 隊 | {}ms/步",
        season,
        timestamp_human(),
        div1_ids.len(),
        east.len(),
        west.len(),
        div2_ids.len(),
        reg_games,
        po_games,
        promo_n,
        time_ms
    );
    cb(header.clone());
    summary.push(header);

    // Track combined Div 1 regular season standings for relegation
    let mut d1_reg_all: Vec<(usize, usize, usize, usize)> = Vec::new();

    // Helper for one Div 1 conference
    let mut run_conf = |conf_name: &str, teams: &[usize]| -> Option<usize> {
        let standings = run_round_robin(
            base_dir,
            &mut records,
            &format!("Div 1 {} 例行賽", conf_name),
            teams,
            reg_games,
            time_ms,
            workers,
            stop,
            cb,
            &mut summary,
        )?;
        d1_reg_all.extend(standings.iter().cloned());

        let seeded: Vec<usize> = if standings.len() >= 10 {
            let pi_hdr = format!("\n--- {} 附加賽 (Play-In) ---", conf_name);
            cb(pi_hdr.clone());
            summary.push(pi_hdr);
            let mut s: Vec<usize> = standings[..6].iter().map(|x| x.0).collect();
            let (t7, t8, t9, t10) = (standings[6].0, standings[7].0, standings[8].0, standings[9].0);
            let (seed7, lose78, _, _) = play_nba_series(base_dir, &mut records, &format!("{} Play-In #7/#8", conf_name), t7, t8, 1, po_games, time_ms, workers, stop, &mut |l| { cb(l.clone()); summary.push(l); });
            if stop.load(Ordering::SeqCst) { return None; }
            let (win910, _, _, _) = play_nba_series(base_dir, &mut records, &format!("{} Play-In #9/#10", conf_name), t9, t10, 1, po_games, time_ms, workers, stop, &mut |l| { cb(l.clone()); summary.push(l); });
            if stop.load(Ordering::SeqCst) { return None; }
            let (seed8, _, _, _) = play_nba_series(base_dir, &mut records, &format!("{} Play-In #8決定戰", conf_name), lose78, win910, 1, po_games, time_ms, workers, stop, &mut |l| { cb(l.clone()); summary.push(l); });
            s.push(seed7);
            s.push(seed8);
            s
        } else if standings.len() >= 8 {
            standings[..8].iter().map(|x| x.0).collect()
        } else if standings.len() >= 4 {
            standings[..4].iter().map(|x| x.0).collect()
        } else {
            standings[..2].iter().map(|x| x.0).collect()
        };

        if stop.load(Ordering::SeqCst) { return None; }
        let po_hdr = format!("\n--- {} 季後賽 (Bo7 七戰四勝) ---", conf_name);
        cb(po_hdr.clone());
        summary.push(po_hdr);

        let mut cur = if seeded.len() == 8 {
            let (w1, _, _, _) = play_nba_series(base_dir, &mut records, &format!("{} R1 #1v#8", conf_name), seeded[0], seeded[7], 4, po_games, time_ms, workers, stop, &mut |l| { cb(l.clone()); summary.push(l); });
            if stop.load(Ordering::SeqCst) { return None; }
            let (w2, _, _, _) = play_nba_series(base_dir, &mut records, &format!("{} R1 #4v#5", conf_name), seeded[3], seeded[4], 4, po_games, time_ms, workers, stop, &mut |l| { cb(l.clone()); summary.push(l); });
            if stop.load(Ordering::SeqCst) { return None; }
            let (w3, _, _, _) = play_nba_series(base_dir, &mut records, &format!("{} R1 #3v#6", conf_name), seeded[2], seeded[5], 4, po_games, time_ms, workers, stop, &mut |l| { cb(l.clone()); summary.push(l); });
            if stop.load(Ordering::SeqCst) { return None; }
            let (w4, _, _, _) = play_nba_series(base_dir, &mut records, &format!("{} R1 #2v#7", conf_name), seeded[1], seeded[6], 4, po_games, time_ms, workers, stop, &mut |l| { cb(l.clone()); summary.push(l); });
            vec![w1, w2, w3, w4]
        } else {
            seeded
        };

        while cur.len() >= 2 && !stop.load(Ordering::SeqCst) {
            let rlabel = if cur.len() == 2 { format!("{} 冠軍賽", conf_name) } else { format!("{} 準決賽", conf_name) };
            let mut next = Vec::new();
            for pair in cur.chunks(2) {
                if pair.len() == 2 {
                    let (w, _, _, _) = play_nba_series(base_dir, &mut records, &rlabel, pair[0], pair[1], 4, po_games, time_ms, workers, stop, &mut |l| { cb(l.clone()); summary.push(l); });
                    next.push(w);
                } else {
                    next.push(pair[0]);
                }
            }
            cur = next;
        }
        cur.first().copied()
    };

    let east_champ = run_conf("東區 East", &east);
    if stop.load(Ordering::SeqCst) { return; }
    let west_champ = run_conf("西區 West", &west);
    if stop.load(Ordering::SeqCst) { return; }

    let mut champ_key = String::new();
    let mut runner_key = String::new();
    if let (Some(ec), Some(wc)) = (east_champ, west_champ) {
        let fh = "\n--- NBA 總冠軍賽 (Finals · Bo7 七戰四勝) ---".to_string();
        cb(fh.clone());
        summary.push(fh);
        let (champ, runner, wa, wb) = play_nba_series(base_dir, &mut records, "NBA Finals", ec, wc, 4, po_games, time_ms, workers, stop, &mut |l| { cb(l.clone()); summary.push(l); });
        champ_key = ROSTER[champ].key.to_string();
        runner_key = ROSTER[runner].key.to_string();
        let win_line = format!(
            "\n🏆 第 {} 季 NBA 總冠軍：{}（{} - {} 擊敗 {}）",
            season,
            ROSTER[champ].name,
            wa.max(wb),
            wa.min(wb),
            runner_key
        );
        cb(win_line.clone());
        summary.push(win_line);
    }
    if stop.load(Ordering::SeqCst) { return; }

    // Div 2 (G-League) round-robin for promotion
    let mut promoted: Vec<String> = Vec::new();
    let mut relegated: Vec<String> = Vec::new();
    if div2_ids.len() >= 2 {
        let Some(d2_standings) = run_round_robin(
            base_dir,
            &mut records,
            "Div 2 發展聯盟例行賽",
            &div2_ids,
            reg_games,
            time_ms,
            workers,
            stop,
            cb,
            &mut summary,
        ) else {
            return;
        };

        // Sort Div 1 combined standings (never relegate the champion or runner-up)
        d1_reg_all.sort_by(|a, b| {
            let pa = a.1 * 3 + a.3;
            let pb = b.1 * 3 + b.3;
            pb.cmp(&pa).then_with(|| b.1.cmp(&a.1))
        });

        let swap_n = promo_n.min(d2_standings.len()).min(d1_reg_all.len().saturating_sub(2));
        if swap_n > 0 {
            for r in &d2_standings[..swap_n] {
                promoted.push(ROSTER[r.0].key.to_string());
            }
            for r in d1_reg_all.iter().rev() {
                let k = ROSTER[r.0].key.to_string();
                if k == champ_key || k == runner_key {
                    continue;
                }
                relegated.push(k);
                if relegated.len() >= swap_n {
                    break;
                }
            }
            let pr_hdr = format!(
                "\n--- 季末升降級結算（{} 上 {} 下）---\n  ⬆ 升級至 Div 1（本盟）：{}\n  ⬇ 降級至 Div 2（發展）：{}",
                swap_n,
                swap_n,
                promoted.join(", "),
                relegated.join(", ")
            );
            cb(pr_hdr.clone());
            summary.push(pr_hdr);

            // Apply swaps
            let promo_set: HashSet<&str> = promoted.iter().map(|s| s.as_str()).collect();
            let rel_set: HashSet<&str> = relegated.iter().map(|s| s.as_str()).collect();
            let mut next_d1: Vec<String> = state.div1.iter().filter(|k| !rel_set.contains(k.as_str())).cloned().collect();
            next_d1.extend(promoted.iter().cloned());
            let mut next_d2: Vec<String> = state.div2.iter().filter(|k| !promo_set.contains(k.as_str())).cloned().collect();
            next_d2.extend(relegated.iter().cloned());
            state.div1 = next_d1;
            state.div2 = next_d2;
        }
    }

    state.history.insert(
        0,
        NbaHistoryRow {
            season,
            champion: champ_key,
            runner_up: runner_key,
            promoted,
            relegated,
        },
    );
    state.season = season + 1;
    save_nba_state(base_dir, &state);

    let done_line = format!("✓ 第 {} 季結算完畢（耗時 {:.1}s），已獨立儲存至 {}", season, t0.elapsed().as_secs_f64(), STATE_FILE);
    cb(done_line.clone());
    summary.push(done_line);

    let rdir = base_dir.join("棋譜紀錄");
    let _ = fs::create_dir_all(&rdir);
    let out_path = rdir.join(format!("nba_s{}_{}.txt", season, timestamp_tag()));
    let content = format!(
        "{}\n\n=== 逐局完整棋譜 ===\n{}",
        summary.join("\n"),
        records.join("\n")
    );
    let _ = fs::write(&out_path, content);
    cb(format!("完整 NBA 季譜已儲存至：{}", out_path.display()));
}
