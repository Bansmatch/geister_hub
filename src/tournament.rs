//! Single-Elimination Knockout Tournament with Random Seeding & Full Replays.

use crate::arena::{count_wld, play_series};
use crate::evolve::{timestamp_human, timestamp_tag};
use crate::rng::Rng;
use crate::roster::{AiCmd, ROSTER};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

fn round_title(remaining: usize) -> String {
    match remaining {
        2 => "總決賽 Final".to_string(),
        4 => "四強賽 Semifinals".to_string(),
        8 => "八強賽 Quarterfinals".to_string(),
        n => format!("{} 強淘汰賽", n),
    }
}

fn play_match(
    base_dir: &Path,
    idx1: usize,
    idx2: usize,
    games: usize,
    time_ms: u32,
    workers: usize,
    round_label: &str,
    rng: &mut Rng,
) -> (usize, String, Vec<String>) {
    let e1 = &ROSTER[idx1];
    let e2 = &ROSTER[idx2];
    let cmd1 = AiCmd::from_entry(base_dir, e1, time_ms, None, None);
    let cmd2 = AiCmd::from_entry(base_dir, e2, time_ms, None, None);

    let outcomes = play_series(&cmd1, &cmd2, games, workers, true);
    let (mut w1, mut w2, mut d) = count_wld(&outcomes);
    let mut replays = vec![format!("\n=== [{}] {} vs {} ({} 場) ===", round_label, e1.name, e2.name, games)];

    for (gi, o) in outcomes.iter().enumerate() {
        let g = gi + 1;
        let swap = g % 2 == 0;
        let p1_label = if swap { e2.name } else { e1.name };
        let p2_label = if swap { e1.name } else { e2.name };
        let win_label = match o.winner {
            0 => "和局",
            1 => e1.name,
            _ => e2.name,
        };
        replays.push(format!(
            "\n--- Game {}/{} | P1={} vs P2={} | Winner={} ({}, {}步) ---",
            g, games, p1_label, p2_label, win_label, o.reason, o.plies
        ));
        replays.extend(o.record.iter().cloned());
    }

    let mut ot_round = 0usize;
    while w1 == w2 && ot_round < 5 {
        ot_round += 1;
        let ot_out = play_series(&cmd1, &cmd2, 2, workers, true);
        let (ow1, ow2, od) = count_wld(&ot_out);
        w1 += ow1;
        w2 += ow2;
        d += od;
        for (gi, o) in ot_out.iter().enumerate() {
            let g = gi + 1;
            let swap = g % 2 == 0;
            let p1_label = if swap { e2.name } else { e1.name };
            let p2_label = if swap { e1.name } else { e2.name };
            let win_label = match o.winner {
                0 => "和局",
                1 => e1.name,
                _ => e2.name,
            };
            replays.push(format!(
                "\n--- [加賽 OT{}-{}] P1={} vs P2={} | Winner={} ({}, {}步) ---",
                ot_round, g, p1_label, p2_label, win_label, o.reason, o.plies
            ));
            replays.extend(o.record.iter().cloned());
        }
    }

    let adv = if w1 > w2 {
        idx1
    } else if w2 > w1 {
        idx2
    } else {
        let pick = if rng.range_usize(2) == 0 { idx1 } else { idx2 };
        replays.push(format!("\n[加賽仍平手，隨機抽籤晉級: {}]", ROSTER[pick].key));
        pick
    };

    let ot_note = if ot_round > 0 {
        format!(" (含加賽 {} 輪)", ot_round)
    } else {
        String::new()
    };
    let summary = format!(
        "  {:<4} vs {:<4} -> {}W - {}L - {}D{} | 晉級: {}",
        e1.key, e2.key, w1, w2, d, ot_note, ROSTER[adv].key
    );
    (adv, summary, replays)
}

pub fn run_knockout(
    base_dir: &Path,
    exclude_csv: &str,
    games: usize,
    time_ms: u32,
    workers: usize,
    include_uct: bool,
    include_random: bool,
) {
    let stop = AtomicBool::new(false);
    let mut cb = |line: String| println!("{}", line);
    run_knockout_cb(base_dir, exclude_csv, games, time_ms, workers, include_uct, include_random, false, &stop, &mut cb);
}

#[allow(clippy::too_many_arguments)]
pub fn run_knockout_cb(
    base_dir: &Path,
    exclude_csv: &str,
    games: usize,
    time_ms: u32,
    workers: usize,
    include_uct: bool,
    include_random: bool,
    trim_byes: bool,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
) {
    let mut excluded: HashSet<String> = exclude_csv
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if !include_uct {
        excluded.insert("uct".into());
    }
    if !include_random {
        excluded.insert("random".into());
    }

    let mut participants = Vec::new();
    for (idx, e) in ROSTER.iter().enumerate() {
        if excluded.contains(e.key) {
            continue;
        }
        let bin = base_dir.join(e.rel_bin);
        if !bin.exists() {
            cb(format!("[略過] 找不到執行檔：{} ({})", e.name, bin.display()));
            continue;
        }
        participants.push(idx);
    }

    if participants.len() < 2 {
        cb("參賽 AI 不足 2 個！".into());
        return;
    }

    // 淘汰末位模式：依 ATP 滾動積分淘汰末位，淘汰數量＝第 1 輪原輪空數
    if trim_byes && participants.len() > 2 {
        let n = participants.len();
        let pow2 = 1usize << (usize::BITS - (n - 1).leading_zeros());
        if pow2 != n {
            let target = pow2 / 2;
            let num_matches = n - target;
            let bye_count = n.saturating_sub(num_matches * 2);
            if bye_count > 0 && n - bye_count >= 2 {
                let pts_map = crate::atp::get_atp_points_map(base_dir);
                participants.sort_by_key(|&i| {
                    let k = crate::roster::norm_key(ROSTER[i].key);
                    pts_map.get(&k).copied().unwrap_or(0)
                });
                let cut: Vec<String> = participants
                    .drain(0..bye_count)
                    .map(|i| {
                        let k = crate::roster::norm_key(ROSTER[i].key);
                        let p = pts_map.get(&k).copied().unwrap_or(0);
                        format!("{}({}分)", ROSTER[i].key, p)
                    })
                    .collect();
                cb(format!("[淘汰末位 {} 位（＝輪空數）]: {}", bye_count, cut.join(", ")));
            }
        }
    }

    let mut rng = Rng::from_entropy();
    rng.shuffle(&mut participants);
    let t0 = Instant::now();

    let mut excl_sorted: Vec<String> = excluded.into_iter().collect();
    excl_sorted.sort();
    let order_str = participants
        .iter()
        .map(|&i| ROSTER[i].key)
        .collect::<Vec<_>>()
        .join(", ");

    let mut bracket_logs = vec![
        "=== Geister 隨機抽籤淘汰賽 ===".to_string(),
        format!(
            "時間: {} | 排除: [{}] | 每場 {} 局 | {}ms/步",
            timestamp_human(),
            excl_sorted.iter().map(|s| format!("'{}'", s)).collect::<Vec<_>>().join(", "),
            games,
            time_ms
        ),
        format!("隨機抽籤順序 ({} 位): {}\n", participants.len(), order_str),
    ];
    for l in &bracket_logs {
        cb(l.clone());
    }

    let mut all_replays = Vec::new();
    let mut current = participants;
    let mut round_num = 1usize;

    while current.len() > 1 {
        if stop.load(Ordering::SeqCst) {
            cb("⏹ 已手動停止淘汰賽。".into());
            return;
        }
        let n = current.len();
        let pow2 = 1usize << (usize::BITS - (n - 1).leading_zeros());
        let (num_matches, label) = if pow2 == n {
            (n / 2, round_title(n))
        } else {
            let target = pow2 / 2;
            (n - target, format!("第 {} 輪預賽 ({} 取 {})", round_num, n, target))
        };

        let header = format!("\n--- {} ---", label);
        cb(header.clone());
        bracket_logs.push(header);

        let mut next_round = Vec::new();
        for m in 0..num_matches {
            if stop.load(Ordering::SeqCst) {
                cb("⏹ 已手動停止淘汰賽。".into());
                return;
            }
            let a = current[m * 2];
            let b = current[m * 2 + 1];
            let (adv, summary, rep) = play_match(base_dir, a, b, games, time_ms, workers, &label, &mut rng);
            cb(summary.clone());
            bracket_logs.push(summary);
            all_replays.extend(rep);
            next_round.push(adv);
        }

        let byes = &current[num_matches * 2..];
        if !byes.is_empty() {
            let bye_str = byes.iter().map(|&i| ROSTER[i].key).collect::<Vec<_>>().join(", ");
            let line = format!("  [輪空直接晉級]: {}", bye_str);
            cb(line.clone());
            bracket_logs.push(line);
            next_round.extend_from_slice(byes);
        }

        current = next_round;
        round_num += 1;
    }

    let champ = &ROSTER[current[0]];
    let finish = format!(
        "\n🏆 本屆淘汰賽總冠軍：{}（總耗時 {:.1}s）",
        champ.name,
        t0.elapsed().as_secs_f64()
    );
    cb(finish.clone());
    bracket_logs.push(finish);

    let replay_dir = base_dir.join("棋譜紀錄");
    let _ = fs::create_dir_all(&replay_dir);
    let out_path = replay_dir.join(format!("knockout_{}.txt", timestamp_tag()));
    let mut full = bracket_logs.join("\n");
    full.push_str("\n\n=== 逐局完整棋譜 ===\n");
    full.push_str(&all_replays.join("\n"));
    full.push('\n');
    let _ = fs::write(&out_path, full);
    cb(format!("完整棋譜已儲存至：{}", out_path.display()));
}
