//! Geister Hub (Rust All-in-One Control Center)
//! Integrates: Self-Evolution, Fine-Tuning, Co-Evolution, Knockout Tournament,
//! Custom Match, Interactive Replay Viewer, and ATP Rolling Ranking.

mod analytics;
mod arena;
mod atp;
mod evolve;
mod gui;
mod nba;
mod replay;
mod rng;
mod roster;
mod tournament;
mod web;

use arena::{count_wld, play_series};
use evolve::{run_co_evolution, run_fine_tune, run_finetune_co_evolution, run_self_evolution, timestamp_tag};
use roster::{find_ai, find_evolvable, AiCmd, EVOLVABLES, ROSTER};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn detect_hw2_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("GEISTER_HW2_DIR") {
        let p = PathBuf::from(env_dir);
        if p.join("final_ai").exists() {
            return p;
        }
    }
    // Prefer current dir if it contains `棋譜紀錄` or `final_ai`.
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("final_ai").exists() && cwd.join("棋譜紀錄").exists() {
            return cwd;
        }
        if cwd.file_name().and_then(|s| s.to_str()) == Some("geister_hub") {
            if let Some(parent) = cwd.parent() {
                if parent.join("final_ai").exists() {
                    return parent.to_path_buf();
                }
            }
        }
    }
    // Fallback: executable lives at hw2/geister_hub/target/release/geister_hub
    if let Ok(exe) = std::env::current_exe() {
        let mut p = exe.as_path();
        for _ in 0..5 {
            if let Some(parent) = p.parent() {
                if parent.join("final_ai").exists() {
                    return parent.to_path_buf();
                }
                p = parent;
            }
        }
    }
    PathBuf::from(".")
}

fn prompt(msg: &str) -> String {
    print!("{}", msg);
    let _ = io::stdout().flush();
    let mut s = String::new();
    let _ = io::stdin().read_line(&mut s);
    s.trim().to_string()
}

fn prompt_usize(msg: &str, default: usize) -> usize {
    let raw = prompt(&format!("{} [預設 {}]: ", msg, default));
    if raw.is_empty() {
        default
    } else {
        raw.parse::<usize>().unwrap_or(default).max(1)
    }
}

fn prompt_u32(msg: &str, default: u32) -> u32 {
    let raw = prompt(&format!("{} [預設 {}]: ", msg, default));
    if raw.is_empty() {
        default
    } else {
        raw.parse::<u32>().unwrap_or(default).max(5)
    }
}

fn pick_evolvable(label: &str, default_key: &str) -> &'static roster::EvolvableSpec {
    let keys: Vec<&str> = EVOLVABLES.iter().map(|e| e.key).collect();
    loop {
        let raw = prompt(&format!("{} ({}) [預設 {}]: ", label, keys.join("/"), default_key));
        let pick = if raw.is_empty() { default_key } else { raw.as_str() };
        if let Some(spec) = find_evolvable(pick) {
            return spec;
        }
        println!("  無效的 AI，請輸入 {}", keys.join(" / "));
    }
}

fn run_custom_match(base_dir: &Path, workers: usize) {
    println!("\n=== 自訂對戰擂台 ===");
    for (i, e) in ROSTER.iter().enumerate() {
        let ok = if base_dir.join(e.rel_bin).exists() { "OK" } else { "缺檔" };
        println!("  {:2}. {} [{}]", i + 1, e.name, ok);
    }
    let a1 = prompt("選擇 AI 1 (編號或名稱) [預設 v15]: ");
    let a2 = prompt("選擇 AI 2 (編號或名稱) [預設 v13]: ");
    let e1 = find_ai(if a1.is_empty() { "v15" } else { &a1 }).map(|x| x.1);
    let e2 = find_ai(if a2.is_empty() { "v13" } else { &a2 }).map(|x| x.1);
    let (e1, e2) = match (e1, e2) {
        (Some(x), Some(y)) => (x, y),
        _ => {
            println!("找不到指定的 AI。");
            return;
        }
    };
    let games = prompt_usize("對戰局數", 20);
    let time_ms = prompt_u32("每步思考時間 (ms)", 50);

    let cmd1 = AiCmd::from_entry(base_dir, e1, time_ms, None, None);
    let cmd2 = AiCmd::from_entry(base_dir, e2, time_ms, None, None);
    println!("\n開打：{} VS {} ({} 局, {}ms/步, {} 執行緒)...", e1.name, e2.name, games, time_ms, workers);
    let t0 = Instant::now();
    let outcomes = play_series(&cmd1, &cmd2, games, workers, true);
    let (w1, w2, d) = count_wld(&outcomes);
    let mut reasons: HashMap<String, usize> = HashMap::new();
    let mut total_plies = 0usize;
    let mut all_replays = vec![format!(
        "=== Geister 對戰棋譜：{} vs {} ({} 場, {}ms/步) ===\n",
        e1.name, e2.name, games, time_ms
    )];
    for (gi, o) in outcomes.iter().enumerate() {
        let g = gi + 1;
        let swap = g % 2 == 0;
        *reasons.entry(o.reason.clone()).or_insert(0) += 1;
        total_plies += o.plies;
        let p1_label = if swap { e2.name } else { e1.name };
        let p2_label = if swap { e1.name } else { e2.name };
        let win_label = match o.winner { 0 => "和局", 1 => e1.name, _ => e2.name };
        all_replays.push(format!(
            "\n--- Game {}/{} | P1={} vs P2={} | Winner={} ({}, {}步) ---",
            g, games, p1_label, p2_label, win_label, o.reason, o.plies
        ));
        all_replays.extend(o.record.iter().cloned());
    }

    let dec = w1 + w2;
    let wr1 = if dec > 0 { (w1 as f64 / dec as f64) * 100.0 } else { 50.0 };
    println!("\n=== 對戰結算 ===");
    println!("AI 1 ({}): {}W ({:.1}%)", e1.key, w1, w1 as f64 / games as f64 * 100.0);
    println!("AI 2 ({}): {}W ({:.1}%)", e2.key, w2, w2 as f64 / games as f64 * 100.0);
    println!("和局: {} 場 | 扣除和局後 AI 1 勝率: {:.1}%", d, wr1);
    println!("平均步數: {:.1} | 耗時: {:.2}s | 結束原因: {:?}", total_plies as f64 / games as f64, t0.elapsed().as_secs_f64(), reasons);

    let replay_dir = base_dir.join("棋譜紀錄");
    let _ = fs::create_dir_all(&replay_dir);
    let path = replay_dir.join(format!("match_{}.txt", timestamp_tag()));
    let _ = fs::write(&path, all_replays.join("\n") + "\n");
    println!("完整棋譜已儲存至：{}", path.display());
}

fn interactive_menu(base_dir: &Path) {
    let default_workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4);

    loop {
        println!("\n╔══════════════════════════════════════════════╗");
        println!("║     Geister Hub — Rust 多核心全功能中控台     ║");
        println!("╠══════════════════════════════════════════════╣");
        println!("║  1. 自我進化 (Self-Evolution)                ║");
        println!("║  2. 微調進化 (Fine-Tune / Coordinate Ascent) ║");
        println!("║  3. 共同進化 (Co-Evolution)                  ║");
        println!("║  4. 隨機淘汰賽 (Knockout Tournament)         ║");
        println!("║  5. 看棋譜 (Interactive Replay Viewer)       ║");
        println!("║  6. ATP 滾動積分排名 (ATP Ranking)           ║");
        println!("║  7. 自訂單挑對戰 (Custom Match)              ║");
        println!("║  0. 離開                                     ║");
        println!("╚══════════════════════════════════════════════╝");
        println!("工作目錄：{} | 預設執行緒：{}", base_dir.display(), default_workers);

        match prompt("請選擇功能 [0-7]: ").as_str() {
            "1" => {
                let spec = pick_evolvable("選擇要進化的 AI", "v15");
                let gens = prompt_usize("進化代數", 8);
                let cands = prompt_usize("每代候選數", 3);
                let games = prompt_usize("每組對戰局數", 20);
                let ms = prompt_u32("每步思考時間 (ms)", 50);
                let j = prompt_usize("平行執行緒數", default_workers);
                run_self_evolution(base_dir, spec, gens, cands, games, ms, j);
            }
            "2" => {
                let spec = pick_evolvable("選擇要微調的 AI", "v15");
                let rounds = prompt_usize("微調輪數", 3);
                let games = prompt_usize("每步評估局數", 16);
                let ms = prompt_u32("每步思考時間 (ms)", 50);
                let j = prompt_usize("平行執行緒數", default_workers);
                run_fine_tune(base_dir, spec, rounds, games, ms, j);
            }
            "3" => {
                let sa = pick_evolvable("選擇 AI A", "v15");
                let sb = pick_evolvable("選擇 AI B", "v16");
                let rounds = prompt_usize("共同進化輪數", 8);
                let cands = prompt_usize("每輪候選數", 3);
                let games = prompt_usize("每組對戰局數", 20);
                let ms = prompt_u32("每步思考時間 (ms)", 50);
                let j = prompt_usize("平行執行緒數", default_workers);
                run_co_evolution(base_dir, sa, sb, rounds, cands, games, ms, j);
            }
            "4" => {
                let excl = prompt("排除的 AI [預設 v0,v3,v6,v12]: ");
                let excl = if excl.is_empty() { "v0,v3,v6,v12" } else { excl.as_str() };
                let games = prompt_usize("每場局數", 20);
                let ms = prompt_u32("每步思考時間 (ms)", 50);
                let j = prompt_usize("平行執行緒數", default_workers);
                tournament::run_knockout(base_dir, excl, games, ms, j, false, false);
            }
            "5" => replay::run_replay_viewer(base_dir),
            "6" => {
                let mode = prompt("模式: [Enter=滾動最近12場 / a=歷史全部 / 數字=自訂場數]: ");
                if mode.eq_ignore_ascii_case("a") {
                    atp::run_atp_ranking(base_dir, 12, true);
                } else if let Ok(w) = mode.parse::<usize>() {
                    atp::run_atp_ranking(base_dir, w.max(1), false);
                } else {
                    atp::run_atp_ranking(base_dir, 12, false);
                }
            }
            "7" => run_custom_match(base_dir, default_workers),
            "0" | "q" | "exit" => break,
            _ => println!("請輸入 0~7。"),
        }
    }
}

fn main() {
    let base_dir = detect_hw2_dir();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        gui::run_native_gui(base_dir);
        return;
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4);

    match args[0].as_str() {
        "cli" => interactive_menu(&base_dir),
        "gui" => gui::run_native_gui(base_dir),
        "web" => {
            let port = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(18765);
            web::run_gui(&base_dir, port, true);
        }
        "atp" => {
            let mut window = 12usize;
            let mut all = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--all" => all = true,
                    "-w" | "--window" if i + 1 < args.len() => {
                        window = args[i + 1].parse().unwrap_or(12);
                        i += 1;
                    }
                    _ => {}
                }
                i += 1;
            }
            atp::run_atp_ranking(&base_dir, window, all);
        }
        "ko" | "knockout" => {
            let games = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20);
            let ms = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(50);
            tournament::run_knockout(&base_dir, "v0,v3,v6,v12", games, ms, workers, false, false);
        }
        "replay" => replay::run_replay_viewer(&base_dir),
        "evolve" => {
            let key = args.get(1).map(|s| s.as_str()).unwrap_or("v15");
            let gens = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(8);
            let cands = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3);
            let games = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(20);
            let ms = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(50);
            if let Some(spec) = find_evolvable(key) {
                run_self_evolution(&base_dir, spec, gens, cands, games, ms, workers);
            } else {
                eprintln!("支援的進化 AI：v15 / v13 / v16 / v14");
            }
        }
        "finetune" => {
            let key = args.get(1).map(|s| s.as_str()).unwrap_or("v15");
            let rounds = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3);
            let games = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(16);
            let ms = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(50);
            if let Some(spec) = find_evolvable(key) {
                run_fine_tune(&base_dir, spec, rounds, games, ms, workers);
            } else {
                eprintln!("支援的微調 AI：v15 / v13 / v16 / v14");
            }
        }
        "coevolve" => {
            let ka = args.get(1).map(|s| s.as_str()).unwrap_or("v15");
            let kb = args.get(2).map(|s| s.as_str()).unwrap_or("v16");
            let rounds = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(8);
            let cands = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(3);
            let games = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(20);
            let ms = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(50);
            match (find_evolvable(ka), find_evolvable(kb)) {
                (Some(sa), Some(sb)) => run_co_evolution(&base_dir, sa, sb, rounds, cands, games, ms, workers),
                _ => eprintln!("支援的共同進化 AI：v15 / v13 / v16 / v14"),
            }
        }
        "match" => run_custom_match(&base_dir, workers),
        "ftcoevolve" => {
            let a1 = args.get(2).map(|s| s.as_str()).unwrap_or("v10-v4");
            let a2 = args.get(3).map(|s| s.as_str()).unwrap_or("v17");
            let rounds = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(2);
            let games = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(20);
            let ms = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(50);
            match (find_evolvable(a1), find_evolvable(a2)) {
                (Some(sa), Some(sb)) => run_finetune_co_evolution(&base_dir, sa, sb, rounds, games, ms, workers),
                _ => eprintln!("支援微調共同進化的 AI: {}", EVOLVABLES.iter().map(|e| e.key).collect::<Vec<_>>().join(", ")),
            }
        }
        _ => {
            println!("用法: geister_hub [ko [games] [ms] | atp [-w N|--all] | evolve <ai> [gens] [cands] [games] [ms] | finetune <ai> [rounds] [games] [ms] | coevolve <ai1> <ai2> [rounds] [cands] [games] [ms] | ftcoevolve <ai1> <ai2> [rounds] [games] [ms] | replay | match]");
        }
    }
}
