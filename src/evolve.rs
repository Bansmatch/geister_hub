//! Self-Evolution, Fine-Tuning (Coordinate Ascent), and Co-Evolution.

use crate::arena::{count_wld, play_series};
use crate::rng::Rng;
use crate::roster::{
    build_evolvable_cmd, load_champion_weights, save_champion_weights, EvolvableSpec,
};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub fn timestamp_tag() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Simple UTC+8 formatted tag YYYYMMDD_HHMMSS
    let s = secs + 8 * 3600;
    let days = s / 86400;
    let rem = s % 86400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let (y, m, d) = days_to_ymd(days as i64);
    format!("{:04}{:02}{:02}_{:02}{:02}{:02}", y, m, d, hh, mm, ss)
}

pub fn timestamp_human() -> String {
    let t = timestamp_tag();
    format!(
        "{}-{}-{} {}:{}:{}",
        &t[0..4], &t[4..6], &t[6..8], &t[9..11], &t[11..13], &t[13..15]
    )
}

fn days_to_ymd(z: i64) -> (i64, u32, u32) {
    // Howard Hinnant's civil_from_days algorithm
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32)
}

fn enforce_constraints(spec: &EvolvableSpec, w: &mut [f64]) {
    if spec.is_uct {
        w[0] = w[0].clamp(0.4, 2.8);
        w[1] = w[1].clamp(250.0, 1100.0);
        for v in &mut w[2..9] {
            *v = v.max(10.0);
        }
        w[4] = w[4].max(w[3] + 200.0);
        for v in &mut w[9..] {
            *v = v.clamp(0.0, 2.5);
        }
    } else {
        let eval_len = w.len().min(16);
        for v in &mut w[..eval_len] {
            *v = v.max(5.0);
        }
        if w.len() >= 13 {
            w[1] = w[1].max(w[0] + 50.0);
            w[2] = w[2].max(w[1] + 80.0);
            w[4] = w[4].max(w[3] + 50.0);
            w[5] = w[5].max(w[4] + 100.0);
            w[11] = w[11].max(w[10] + 50.0);
            w[12] = w[12].max(w[11] + 100.0);
        }
        if w.len() > 16 {
            for v in &mut w[16..] {
                *v = v.clamp(0.0, 2.5);
            }
        }
    }
}

fn mutate(spec: &EvolvableSpec, w: &[f64], rng: &mut Rng) -> Vec<f64> {
    let mut c = w.to_vec();
    let k = if rng.range_usize(2) == 0 { 2 } else { 3 };
    for i in rng.sample_indices(c.len(), k) {
        if spec.is_uct {
            if i == 0 {
                c[i] += rng.range_f64(-0.20, 0.20);
            } else if i == 1 {
                c[i] *= rng.range_f64(0.88, 1.14);
            } else if i < 9 {
                c[i] *= rng.range_f64(0.90, 1.12);
            } else {
                c[i] += rng.range_f64(-0.20, 0.20);
            }
        } else if i < 16 {
            c[i] *= rng.range_f64(0.90, 1.12);
        } else {
            c[i] += rng.range_f64(-0.25, 0.25);
        }
    }
    enforce_constraints(spec, &mut c);
    c
}

fn save_evo_log(base_dir: &Path, prefix: &str, logs: &[String]) {
    let dir = base_dir.join("進化紀錄");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(format!("{}_{}.txt", prefix, timestamp_tag()));
    let _ = fs::write(&path, logs.join("\n") + "\n");
    println!("進化紀錄已儲存至：{}", path.display());
}

/// 1. Self-Evolution: mutate champion, play vs current champion, promote if stronger.
pub fn run_self_evolution(
    base_dir: &Path,
    spec: &EvolvableSpec,
    gens: usize,
    candidates: usize,
    games: usize,
    time_ms: u32,
    workers: usize,
) {
    let stop = AtomicBool::new(false);
    let mut cb = |line: String| println!("{}", line);
    run_self_evolution_cb(base_dir, spec, gens, candidates, games, time_ms, workers, &stop, &mut cb);
}

pub fn run_self_evolution_cb(
    base_dir: &Path,
    spec: &EvolvableSpec,
    gens: usize,
    candidates: usize,
    games: usize,
    time_ms: u32,
    workers: usize,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
) {
    let mut rng = Rng::from_entropy();
    let mut champ = load_champion_weights(base_dir, spec);
    let mut upgrades = 0usize;
    let t0 = Instant::now();
    let mut logs = vec![format!(
        "=== Rust 自我進化：{} ({} 代, 每代 {} 候選, 每組 {} 局, {}ms/步, {} 執行緒) ===",
        spec.key, gens, candidates, games, time_ms, workers
    )];
    cb(logs[0].clone());

    for g in 1..=gens {
        if stop.load(Ordering::SeqCst) {
            cb("⏹ 已手動停止自我進化。".into());
            break;
        }
        let mut best_cand: Option<Vec<f64>> = None;
        let mut best_diff: isize = 0;
        let mut best_wld = (0, 0, 0);

        let champ_cmd = build_evolvable_cmd(base_dir, spec, &champ, time_ms);
        for ci in 1..=candidates {
            if stop.load(Ordering::SeqCst) { break; }
            let cand = mutate(spec, &champ, &mut rng);
            let cand_cmd = build_evolvable_cmd(base_dir, spec, &cand, time_ms);
            let (w1, w2, d) = count_wld(&play_series(&cand_cmd, &champ_cmd, games, workers, false));
            let diff = w1 as isize - w2 as isize;
            let line = format!("  [G{}/{} c{}] 候選 {}W - 冠軍 {}W - {}D (diff {:+})", g, gens, ci, w1, w2, d, diff);
            cb(line.clone());
            logs.push(line);
            if diff > best_diff {
                best_diff = diff;
                best_cand = Some(cand);
                best_wld = (w1, w2, d);
            }
        }

        if let Some(cand) = best_cand {
            let msg = format!(
                "  -> 第 {} 代晉升！({}W-{}L-{}D) 更新權重並重編譯",
                g, best_wld.0, best_wld.1, best_wld.2
            );
            cb(msg.clone());
            logs.push(msg);
            champ = cand;
            upgrades += 1;
            let _ = save_champion_weights(base_dir, spec, &champ, &format!("rust_self_evolve G{}", g));
        } else {
            let msg = format!("  -> 第 {} 代維持原冠軍", g);
            cb(msg.clone());
            logs.push(msg);
        }
    }

    let done = format!("完成！耗時 {:.1}s | 總升級次數: {}", t0.elapsed().as_secs_f64(), upgrades);
    cb(done.clone());
    logs.push(done);
    save_evo_log(base_dir, &format!("rust_evolve_{}", spec.key), &logs);
}

/// 2. Fine-Tuning (Coordinate Ascent): sweep each parameter +/- step, shrink step per round.
pub fn run_fine_tune(
    base_dir: &Path,
    spec: &EvolvableSpec,
    rounds: usize,
    games: usize,
    time_ms: u32,
    workers: usize,
) {
    let stop = AtomicBool::new(false);
    let mut cb = |line: String| println!("{}", line);
    run_fine_tune_cb(base_dir, spec, rounds, games, time_ms, workers, &stop, &mut cb);
}

pub fn run_fine_tune_cb(
    base_dir: &Path,
    spec: &EvolvableSpec,
    rounds: usize,
    games: usize,
    time_ms: u32,
    workers: usize,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
) {
    let mut champ = load_champion_weights(base_dir, spec);
    let mut upgrades = 0usize;
    let t0 = Instant::now();
    let mut logs = vec![format!(
        "=== Rust 系統性微調進化（Coordinate Ascent）：{} ({} 輪, 每步 {} 局, {}ms/步) ===",
        spec.key, rounds, games, time_ms
    )];
    cb(logs[0].clone());

    for r in 1..=rounds {
        if stop.load(Ordering::SeqCst) { break; }
        let scale = 0.7_f64.powi((r - 1) as i32);
        let r_header = format!("\n--- 第 {}/{} 輪（步幅倍率 {:.2}）---", r, rounds, scale);
        cb(r_header.clone());
        logs.push(r_header);

        for i in 0..spec.names.len() {
            if stop.load(Ordering::SeqCst) { break; }
            let base_val = champ[i];
            let step = if spec.is_uct && (i == 0 || i >= 9) {
                0.15 * scale
            } else if !spec.is_uct && i >= 16 {
                0.15 * scale
            } else {
                (base_val * 0.08 * scale).max(2.0)
            };

            let mut best_cand: Option<(Vec<f64>, f64, usize, usize, usize)> = None;
            let mut best_diff: isize = 0;
            let champ_cmd = build_evolvable_cmd(base_dir, spec, &champ, time_ms);

            for &dir in &[1.0_f64, -1.0_f64] {
                let mut cand = champ.clone();
                cand[i] = base_val + dir * step;
                enforce_constraints(spec, &mut cand);
                if (cand[i] - base_val).abs() < 1e-6 {
                    continue;
                }
                let cand_cmd = build_evolvable_cmd(base_dir, spec, &cand, time_ms);
                let (w1, w2, d) = count_wld(&play_series(&cand_cmd, &champ_cmd, games, workers, false));
                let diff = w1 as isize - w2 as isize;
                if diff > best_diff {
                    best_diff = diff;
                    best_cand = Some((cand, base_val + dir * step, w1, w2, d));
                }
            }

            if let Some((cand, new_v, w1, w2, d)) = best_cand {
                let cand_cmd = build_evolvable_cmd(base_dir, spec, &cand, time_ms);
                let (vw1, vw2, vd) = count_wld(&play_series(&cand_cmd, &champ_cmd, 20, workers, false));
                if vw1 > vw2 {
                    let msg = format!(
                        "  [UP] {:13}: {:.2} -> {:.2} (初試 {}-{}-{}, 複驗 {}-{}-{})",
                        spec.names[i], base_val, new_v, w1, w2, d, vw1, vw2, vd
                    );
                    cb(msg.clone());
                    logs.push(msg);
                    champ = cand;
                    upgrades += 1;
                    let _ = save_champion_weights(
                        base_dir,
                        spec,
                        &champ,
                        &format!("rust_finetune R{} {}", r, spec.names[i]),
                    );
                } else {
                    let msg = format!(
                        "  [--] {:13}: {:.2} -> {:.2} 複驗未過 ({}-{}-{})",
                        spec.names[i], base_val, new_v, vw1, vw2, vd
                    );
                    cb(msg.clone());
                    logs.push(msg);
                }
            }
        }
    }

    let done = format!("\n完成！耗時 {:.1}s | 總微調升級: {}", t0.elapsed().as_secs_f64(), upgrades);
    cb(done.clone());
    logs.push(done);
    save_evo_log(base_dir, &format!("rust_finetune_{}", spec.key), &logs);
}

/// 3. Co-Evolution: alternating mutation rounds between two evolvable AIs.
pub fn run_co_evolution(
    base_dir: &Path,
    spec_a: &EvolvableSpec,
    spec_b: &EvolvableSpec,
    rounds: usize,
    candidates: usize,
    games: usize,
    time_ms: u32,
    workers: usize,
) {
    let stop = AtomicBool::new(false);
    let mut cb = |line: String| println!("{}", line);
    run_co_evolution_cb(base_dir, spec_a, spec_b, rounds, candidates, games, time_ms, workers, &stop, &mut cb);
}

pub fn run_co_evolution_cb(
    base_dir: &Path,
    spec_a: &EvolvableSpec,
    spec_b: &EvolvableSpec,
    rounds: usize,
    candidates: usize,
    games: usize,
    time_ms: u32,
    workers: usize,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
) {
    let mut rng = Rng::from_entropy();
    let mut wa = load_champion_weights(base_dir, spec_a);
    let mut wb = load_champion_weights(base_dir, spec_b);
    let mut up_a = 0usize;
    let mut up_b = 0usize;
    let t0 = Instant::now();
    let mut logs = vec![format!(
        "=== Rust 共同進化：{} <-> {} ({} 輪, {} 候選, {} 局, {}ms/步) ===",
        spec_a.key, spec_b.key, rounds, candidates, games, time_ms
    )];
    cb(logs[0].clone());

    let cmd_a = build_evolvable_cmd(base_dir, spec_a, &wa, time_ms);
    let cmd_b = build_evolvable_cmd(base_dir, spec_b, &wb, time_ms);
    let (mut ba, mut bb, _bd) = count_wld(&play_series(&cmd_a, &cmd_b, games, workers, false));
    let start_line = format!("[Start] {} {}W - {} {}W - {}D", spec_a.key, ba, spec_b.key, bb, _bd);
    cb(start_line.clone());
    logs.push(start_line);

    for r in 1..=rounds {
        if stop.load(Ordering::SeqCst) { break; }
        for turn in 0..2 {
            if stop.load(Ordering::SeqCst) { break; }
            let (me, opp, me_w, opp_w, base_diff) = if turn == 0 {
                (spec_a, spec_b, &mut wa, &wb, ba as isize - bb as isize)
            } else {
                (spec_b, spec_a, &mut wb, &wa, bb as isize - ba as isize)
            };
            let opp_cmd = build_evolvable_cmd(base_dir, opp, opp_w, time_ms);
            let mut best_c: Option<Vec<f64>> = None;
            let mut best_res = (0, 0, 0);
            let mut best_d = base_diff;

            for ci in 1..=candidates {
                if stop.load(Ordering::SeqCst) { break; }
                let cand = mutate(me, me_w, &mut rng);
                let cand_cmd = build_evolvable_cmd(base_dir, me, &cand, time_ms);
                let (wm, wo, dd) = count_wld(&play_series(&cand_cmd, &opp_cmd, games, workers, false));
                let line = format!("  [R{} {} c{}] {}:{} - {}:{} - {}D", r, me.key, ci, me.key, wm, opp.key, wo, dd);
                cb(line.clone());
                logs.push(line);
                if (wm as isize - wo as isize) > best_d {
                    best_d = wm as isize - wo as isize;
                    best_c = Some(cand);
                    best_res = (wm, wo, dd);
                }
            }

            if let Some(cand) = best_c {
                let cand_cmd = build_evolvable_cmd(base_dir, me, &cand, time_ms);
                let cur_cmd = build_evolvable_cmd(base_dir, me, me_w, time_ms);
                let (vw1, vw2, vd) = count_wld(&play_series(&cand_cmd, &cur_cmd, 20, workers, false));
                if vw1 > vw2 {
                    *me_w = cand;
                    let _ = save_champion_weights(
                        base_dir,
                        me,
                        me_w,
                        &format!("rust_coevolve_{}_{} R{}", spec_a.key, spec_b.key, r),
                    );
                    if turn == 0 {
                        up_a += 1;
                        ba = best_res.0;
                        bb = best_res.1;
                    } else {
                        up_b += 1;
                        bb = best_res.0;
                        ba = best_res.1;
                    }
                    let msg = format!("  -> {} 升級成功！(self {}W-{}L-{}D)", me.key, vw1, vw2, vd);
                    cb(msg.clone());
                    logs.push(msg);
                } else {
                    let msg = format!("  -> {} 自檢未通過 ({}W-{}L-{}D)", me.key, vw1, vw2, vd);
                    cb(msg.clone());
                    logs.push(msg);
                }
            }
        }
    }

    let done = format!(
        "完成！耗時 {:.1}s | 升級次數: {}={}, {}={}",
        t0.elapsed().as_secs_f64(), spec_a.key, up_a, spec_b.key, up_b
    );
    cb(done.clone());
    logs.push(done);
    save_evo_log(base_dir, &format!("rust_coevolve_{}_{}", spec_a.key, spec_b.key), &logs);
}

/// 4. Fine-Tune Co-Evolution: alternating coordinate ascent (one param ±step at a time)
/// against the partner AI, requiring a self-check victory before promoting.
pub fn run_finetune_co_evolution(
    base_dir: &Path,
    spec_a: &EvolvableSpec,
    spec_b: &EvolvableSpec,
    rounds: usize,
    games: usize,
    time_ms: u32,
    workers: usize,
) {
    let stop = AtomicBool::new(false);
    let mut cb = |line: String| println!("{}", line);
    run_finetune_co_evolution_cb(base_dir, spec_a, spec_b, rounds, games, time_ms, workers, &stop, &mut cb);
}

pub fn run_finetune_co_evolution_cb(
    base_dir: &Path,
    spec_a: &EvolvableSpec,
    spec_b: &EvolvableSpec,
    rounds: usize,
    games: usize,
    time_ms: u32,
    workers: usize,
    stop: &AtomicBool,
    cb: &mut dyn FnMut(String),
) {
    let mut wa = load_champion_weights(base_dir, spec_a);
    let mut wb = load_champion_weights(base_dir, spec_b);
    let mut up_a = 0usize;
    let mut up_b = 0usize;
    let t0 = Instant::now();
    let mut logs = vec![format!(
        "=== Rust 微調共同進化（Coordinate Ascent Co-Evo）：{} <-> {} ({} 輪, 每步 {} 局, {}ms/步) ===",
        spec_a.key, spec_b.key, rounds, games, time_ms
    )];
    cb(logs[0].clone());

    let cmd_a = build_evolvable_cmd(base_dir, spec_a, &wa, time_ms);
    let cmd_b = build_evolvable_cmd(base_dir, spec_b, &wb, time_ms);
    let (mut ba, mut bb, bd) = count_wld(&play_series(&cmd_a, &cmd_b, games, workers, false));
    let start_line = format!("[Start] {} {}W - {} {}W - {}D", spec_a.key, ba, spec_b.key, bb, bd);
    cb(start_line.clone());
    logs.push(start_line);

    for r in 1..=rounds {
        if stop.load(Ordering::SeqCst) { break; }
        let scale = 0.7_f64.powi((r - 1) as i32);
        let rh = format!("\n--- 第 {}/{} 輪（步幅倍率 {:.2}）---", r, rounds, scale);
        cb(rh.clone());
        logs.push(rh);

        for turn in 0..2 {
            if stop.load(Ordering::SeqCst) { break; }
            let (me, opp, me_w, opp_w, cur_diff) = if turn == 0 {
                (spec_a, spec_b, &mut wa, &wb, ba as isize - bb as isize)
            } else {
                (spec_b, spec_a, &mut wb, &wa, bb as isize - ba as isize)
            };
            let opp_cmd = build_evolvable_cmd(base_dir, opp, opp_w, time_ms);
            let mut active_diff = cur_diff;
            let th = format!("  >> {} 微調對戰 {}", me.key, opp.key);
            cb(th.clone());
            logs.push(th);

            for i in 0..me.names.len() {
                if stop.load(Ordering::SeqCst) { break; }
                let base_val = me_w[i];
                let step = if me.is_uct && (i == 0 || i >= 9) {
                    0.15 * scale
                } else if !me.is_uct && i >= 16 {
                    0.15 * scale
                } else {
                    (base_val * 0.08 * scale).max(2.0)
                };

                let mut best_cand: Option<(Vec<f64>, f64, usize, usize, usize)> = None;
                let mut best_diff = active_diff;

                for &dir in &[1.0_f64, -1.0_f64] {
                    if stop.load(Ordering::SeqCst) { break; }
                    let mut cand = me_w.clone();
                    cand[i] = base_val + dir * step;
                    enforce_constraints(me, &mut cand);
                    if (cand[i] - base_val).abs() < 1e-6 {
                        continue;
                    }
                    let cand_cmd = build_evolvable_cmd(base_dir, me, &cand, time_ms);
                    let (wm, wo, dd) = count_wld(&play_series(&cand_cmd, &opp_cmd, games, workers, false));
                    let diff = wm as isize - wo as isize;
                    if diff > best_diff {
                        best_diff = diff;
                        best_cand = Some((cand, base_val + dir * step, wm, wo, dd));
                    }
                }

                if let Some((cand, new_v, wm, wo, dd)) = best_cand {
                    let cand_cmd = build_evolvable_cmd(base_dir, me, &cand, time_ms);
                    let cur_cmd = build_evolvable_cmd(base_dir, me, me_w, time_ms);
                    let (vw1, vw2, vd) = count_wld(&play_series(&cand_cmd, &cur_cmd, 20, workers, false));
                    if vw1 > vw2 {
                        *me_w = cand;
                        active_diff = best_diff;
                        if turn == 0 {
                            up_a += 1;
                            ba = wm;
                            bb = wo;
                        } else {
                            up_b += 1;
                            bb = wm;
                            ba = wo;
                        }
                        let _ = save_champion_weights(
                            base_dir,
                            me,
                            me_w,
                            &format!("rust_ftco_{}_{} R{} {}", spec_a.key, spec_b.key, r, me.names[i]),
                        );
                        let msg = format!(
                            "    [UP] {} {:13}: {:.2} -> {:.2} (對{} {}-{}-{}, 自檢 {}-{}-{})",
                            me.key, me.names[i], base_val, new_v, opp.key, wm, wo, dd, vw1, vw2, vd
                        );
                        cb(msg.clone());
                        logs.push(msg);
                    } else {
                        let msg = format!(
                            "    [--] {} {:13}: {:.2} -> {:.2} 自檢未過 ({}-{}-{})",
                            me.key, me.names[i], base_val, new_v, vw1, vw2, vd
                        );
                        cb(msg.clone());
                        logs.push(msg);
                    }
                }
            }
        }
    }

    let done = format!(
        "\n完成！耗時 {:.1}s | 升級次數: {}={}, {}={}",
        t0.elapsed().as_secs_f64(), spec_a.key, up_a, spec_b.key, up_b
    );
    cb(done.clone());
    logs.push(done);
    save_evo_log(base_dir, &format!("rust_ftco_{}_{}", spec_a.key, spec_b.key), &logs);
}
