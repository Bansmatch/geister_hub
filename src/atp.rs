//! ATP Rolling Ranking Points System (matches atp_ranking.py exactly).

use crate::evolve::timestamp_human;
use crate::roster::norm_key;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const KO_CHAMP: u32 = 2000;
const KO_FINAL: u32 = 1200;
const KO_SF: u32 = 720;
const KO_QF: u32 = 360;
const KO_R1: u32 = 90;
const LEAGUE_RANK_PTS: [u32; 5] = [1000, 600, 360, 180, 90];
const SWISS_RANK_PTS: [u32; 6] = [1500, 1000, 600, 360, 180, 90];

#[derive(Default)]
struct Stats {
    pts: u32,
    ko_pts: u32,
    lg_pts: u32,
    sw_pts: u32,
    titles: u32,
    finals: u32,
    sfs: u32,
    w: u32,
    l: u32,
    d: u32,
    events: u32,
}

fn disp_width(s: &str) -> usize {
    s.chars()
        .map(|c| {
            let cp = c as u32;
            if (0x2E80..=0x9FFF).contains(&cp)
                || (0xF900..=0xFAFF).contains(&cp)
                || (0xFF00..=0xFF60).contains(&cp)
                || (0xFFE0..=0xFFE6).contains(&cp)
                || (0x1F300..=0x1FAFF).contains(&cp)
            {
                2
            } else {
                1
            }
        })
        .sum()
}

fn pad_left(s: &str, width: usize) -> String {
    let w = disp_width(s);
    if w >= width {
        s.to_string()
    } else {
        format!("{}{}", " ".repeat(width - w), s)
    }
}

fn pad_right(s: &str, width: usize) -> String {
    let w = disp_width(s);
    if w >= width {
        s.to_string()
    } else {
        format!("{}{}", s, " ".repeat(width - w))
    }
}

fn sort_key(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let bytes = name.as_bytes();
    if bytes.len() >= 15 {
        for i in 0..=bytes.len() - 15 {
            if bytes[i + 8] == b'_'
                && bytes[i..i + 8].iter().all(|b| b.is_ascii_digit())
                && bytes[i + 9..i + 15].iter().all(|b| b.is_ascii_digit())
            {
                return name[i..i + 15].to_string();
            }
        }
    }
    name.to_string()
}

fn parse_ko_match_line(s: &str) -> Option<(String, String, u32, u32, u32, String)> {
    let (left, right) = s.split_once(" -> ")?;
    let (l_k1, l_k2) = left.split_once(" vs ")?;
    let (rec_part, adv_part) = right.split_once("晉級:")?;
    let adv = norm_key(adv_part.trim());
    let nums: Vec<u32> = rec_part
        .split(['-', '(', ')', '|'])
        .filter_map(|tok| {
            let t = tok.trim().trim_end_matches(['W', 'L', 'D']);
            t.parse::<u32>().ok()
        })
        .collect();
    if nums.len() < 3 {
        return None;
    }
    Some((
        norm_key(l_k1),
        norm_key(l_k2),
        nums[0],
        nums[1],
        nums[2],
        adv,
    ))
}

fn parse_league_line(s: &str) -> Option<(usize, String, u32, u32, u32)> {
    let (rk_s, rest) = s.split_once('.')?;
    let rk: usize = rk_s.trim().parse().ok()?;
    let (name_s, rec_s) = rest.split_once('|')?;
    let nums: Vec<u32> = rec_s
        .split(['-', '|'])
        .filter_map(|tok| tok.trim().trim_end_matches(['W', 'L', 'D']).parse::<u32>().ok())
        .collect();
    if nums.len() < 3 {
        return None;
    }
    Some((rk, norm_key(name_s), nums[0], nums[1], nums[2]))
}

pub fn run_atp_ranking(base_dir: &Path, window: usize, count_all: bool) {
    let _ = compute_atp_internal(base_dir, window, count_all, true);
}

pub fn compute_atp_json(base_dir: &Path, window: usize, count_all: bool) -> String {
    compute_atp_internal(base_dir, window, count_all, false)
}

fn compute_atp_internal(base_dir: &Path, window: usize, count_all: bool, print_cli: bool) -> String {
    let replay_dir = base_dir.join("棋譜紀錄");
    let mut all_files: Vec<PathBuf> = fs::read_dir(&replay_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            name.ends_with(".txt")
                && (name.starts_with("knockout_")
                    || name.starts_with("league_")
                    || name.starts_with("swiss_"))
        })
        .collect();
    all_files.sort_by_key(|p| sort_key(p));

    let files: &[PathBuf] = if count_all || all_files.len() <= window {
        &all_files
    } else {
        &all_files[all_files.len() - window.max(1)..]
    };

    let mode_label = if count_all {
        format!("歷史全部（{} 場）", files.len())
    } else {
        format!("滾動最近 {} 場（ATP 滾動積分）", files.len())
    };

    let (stats, event_logs) = tally_events(files);

    let all_sw: Vec<PathBuf> = all_files
        .iter()
        .filter(|p| p.file_name().unwrap_or_default().to_string_lossy().starts_with("swiss_"))
        .cloned()
        .collect();
    let sw_slice: &[PathBuf] = if count_all || all_sw.len() <= window.max(1) {
        &all_sw
    } else {
        &all_sw[all_sw.len() - window.max(1)..]
    };
    let (sw_stats, _) = tally_events(sw_slice);

    let all_ko: Vec<PathBuf> = all_files
        .iter()
        .filter(|p| p.file_name().unwrap_or_default().to_string_lossy().starts_with("knockout_"))
        .cloned()
        .collect();
    let ko_slice: &[PathBuf] = if count_all || all_ko.len() <= window.max(1) {
        &all_ko
    } else {
        &all_ko[all_ko.len() - window.max(1)..]
    };
    let (ko_stats, _) = tally_events(ko_slice);

    let mut ranked: Vec<(String, Stats)> = stats.into_iter().collect();
    ranked.sort_by(|a, b| {
        b.1.pts
            .cmp(&a.1.pts)
            .then_with(|| b.1.titles.cmp(&a.1.titles))
            .then_with(|| b.1.w.cmp(&a.1.w))
    });

    if print_cli {
        println!("\n=== Geister AI ATP 積分排行榜（{}）===", mode_label);
        println!(
            "{} {} {} {} {} {} {} {}",
            pad_left("Rank", 4),
            pad_right("AI", 12),
            pad_left("積分", 7),
            pad_left("冠軍", 5),
            pad_left("亞軍", 5),
            pad_left("四強", 5),
            pad_right("總戰績(W-L-D)", 15),
            pad_left("勝率", 7),
        );
        println!("{}", "-".repeat(66));
    }

    let mut md = vec![
        "# Geister AI ATP 積分排行榜".to_string(),
        String::new(),
        format!("> 模式：{} ｜ 更新時間：`{}` ｜ 計入 `knockout_*.txt`、`league_*.txt`、`swiss_*.txt`", mode_label, timestamp_human()),
        String::new(),
        "| Rank | AI | 總積分 | 冠軍 | 亞軍 | 四強 | 總戰績 (W-L-D) | 勝率 | 淘汰賽積分 | 聯賽積分 | 瑞士制積分 |".to_string(),
        "| :---: | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |".to_string(),
    ];
    let mut rows_json = Vec::new();

    for (i, (k, st)) in ranked.iter().enumerate() {
        let dec = st.w + st.l;
        let wr = if dec > 0 { (st.w as f64 / dec as f64) * 100.0 } else { 0.0 };
        let wld = format!("{}-{}-{}", st.w, st.l, st.d);
        if print_cli {
            println!(
                "{} {} {} {} {} {} {} {}",
                pad_left(&(i + 1).to_string(), 4),
                pad_right(k, 12),
                pad_left(&st.pts.to_string(), 7),
                pad_left(&st.titles.to_string(), 5),
                pad_left(&st.finals.to_string(), 5),
                pad_left(&st.sfs.to_string(), 5),
                pad_right(&wld, 15),
                pad_left(&format!("{:.1}%", wr), 7),
            );
        }
        md.push(format!(
            "| {} | `{}` | **{}** | {} | {} | {} | {} | {:.1}% | {} | {} | {} |",
            i + 1, k, st.pts, st.titles, st.finals, st.sfs, wld, wr, st.ko_pts, st.lg_pts, st.sw_pts
        ));
        rows_json.push(format!(
            "{{\"key\":\"{}\",\"pts\":{},\"ko_pts\":{},\"sw_pts\":{},\"lg_pts\":{},\"titles\":{},\"finals\":{},\"sfs\":{},\"w\":{},\"l\":{},\"d\":{},\"wr\":{:.2}}}",
            crate::web::json_escape(k), st.pts, st.ko_pts, st.sw_pts, st.lg_pts, st.titles, st.finals, st.sfs, st.w, st.l, st.d, wr
        ));
    }

    md.push(String::new());
    md.push("## 計入賽事明細".to_string());
    md.push(String::new());
    let mut ev_json = Vec::new();
    for (fname, kind, summary) in &event_logs {
        md.push(format!("- `{}`（{}）：{}", fname, kind, summary));
        ev_json.push(format!(
            "{{\"file\":\"{}\",\"kind\":\"{}\",\"summary\":\"{}\"}}",
            crate::web::json_escape(fname),
            crate::web::json_escape(kind),
            crate::web::json_escape(&summary.replace('`', ""))
        ));
    }
    md.push(String::new());

    let out_md = base_dir.join("ATP排名榜.md");
    let _ = fs::write(&out_md, md.join("\n"));
    if print_cli {
        println!("\n完整 ATP 排行榜已更新至：{}", out_md.display());
    }
    format!(
        "{{\"mode\":\"{}\",\"rows\":[{}],\"sw_count\":{},\"sw_rows\":[{}],\"ko_count\":{},\"ko_rows\":[{}],\"events\":[{}]}}",
        crate::web::json_escape(&mode_label),
        rows_json.join(","),
        sw_slice.len(),
        stats_to_json(sw_stats),
        ko_slice.len(),
        stats_to_json(ko_stats),
        ev_json.join(",")
    )
}

fn stats_to_json(stats: HashMap<String, Stats>) -> String {
    let mut ranked: Vec<(String, Stats)> = stats.into_iter().collect();
    ranked.sort_by(|a, b| {
        b.1.pts
            .cmp(&a.1.pts)
            .then_with(|| b.1.titles.cmp(&a.1.titles))
            .then_with(|| b.1.w.cmp(&a.1.w))
    });
    ranked
        .iter()
        .map(|(k, st)| {
            let dec = st.w + st.l;
            let wr = if dec > 0 { (st.w as f64 / dec as f64) * 100.0 } else { 0.0 };
            format!(
                "{{\"key\":\"{}\",\"pts\":{},\"titles\":{},\"finals\":{},\"sfs\":{},\"w\":{},\"l\":{},\"d\":{},\"wr\":{:.2}}}",
                crate::web::json_escape(k), st.pts, st.titles, st.finals, st.sfs, st.w, st.l, st.d, wr
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn tally_events(files: &[PathBuf]) -> (HashMap<String, Stats>, Vec<(String, &'static str, String)>) {
    let mut stats: HashMap<String, Stats> = HashMap::new();
    let mut event_logs: Vec<(String, &'static str, String)> = Vec::new();

    for path in files {
        let fname = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) => continue,
        };

        if fname.starts_with("knockout_") {
            let mut cur_round = "";
            let mut round_losers: HashMap<&str, Vec<String>> = HashMap::new();
            let mut champ = String::new();
            let mut seen: HashSet<String> = HashSet::new();

            for ln in text.lines() {
                let s = ln.trim();
                if s.starts_with("=== 逐局完整棋譜") {
                    break;
                }
                if s.starts_with("--- ") && s.ends_with(" ---") {
                    cur_round = if s.contains("總決賽") || s.contains("Final") {
                        "FINAL"
                    } else if s.contains("四強") || s.contains("Semi") {
                        "SF"
                    } else if s.contains("八強") || s.contains("Quarter") {
                        "QF"
                    } else {
                        "R1"
                    };
                } else if s.contains(" -> ") && s.contains("晉級:") {
                    if let Some((k1, k2, w1, w2, dr, adv)) = parse_ko_match_line(s) {
                        {
                            let s1 = stats.entry(k1.clone()).or_default();
                            s1.w += w1; s1.l += w2; s1.d += dr;
                        }
                        {
                            let s2 = stats.entry(k2.clone()).or_default();
                            s2.w += w2; s2.l += w1; s2.d += dr;
                        }
                        seen.insert(k1.clone());
                        seen.insert(k2.clone());
                        let loser = if adv == k1 { k2 } else { k1 };
                        round_losers.entry(cur_round).or_default().push(loser);
                        if cur_round == "FINAL" {
                            champ = adv;
                        }
                    }
                }
            }

            if !champ.is_empty() {
                seen.insert(champ.clone());
                let c_st = stats.entry(champ.clone()).or_default();
                c_st.pts += KO_CHAMP;
                c_st.ko_pts += KO_CHAMP;
                c_st.titles += 1;

                for &(rname, pts) in &[("FINAL", KO_FINAL), ("SF", KO_SF), ("QF", KO_QF), ("R1", KO_R1)] {
                    if let Some(losers) = round_losers.get(rname) {
                        for loser in losers {
                            let ls = stats.entry(loser.clone()).or_default();
                            ls.pts += pts;
                            ls.ko_pts += pts;
                            if rname == "FINAL" {
                                ls.finals += 1;
                            } else if rname == "SF" {
                                ls.sfs += 1;
                            }
                        }
                    }
                }
                for k in seen {
                    stats.entry(k).or_default().events += 1;
                }
                let runner = round_losers
                    .get("FINAL")
                    .and_then(|v| v.first())
                    .map(|s| s.as_str())
                    .unwrap_or("—");
                event_logs.push((fname, "大滿貫淘汰賽", format!("🏆 `{}` ｜ 🥈 `{}`", champ, runner)));
            }
        } else if fname.starts_with("league_") {
            let mut in_lb = false;
            let mut champ = String::new();
            let mut runner = String::new();
            for ln in text.lines() {
                let s = ln.trim();
                if s.starts_with("--- 總戰績排行榜") {
                    in_lb = true;
                    continue;
                }
                if in_lb && s.starts_with("--- ") {
                    break;
                }
                if in_lb {
                    if let Some((rk, k, w, l, d)) = parse_league_line(s) {
                        let rpts = if rk >= 1 && rk <= LEAGUE_RANK_PTS.len() {
                            LEAGUE_RANK_PTS[rk - 1]
                        } else {
                            45
                        };
                        let tot = rpts + w * 10;
                        let st = stats.entry(k.clone()).or_default();
                        st.pts += tot;
                        st.lg_pts += tot;
                        st.w += w;
                        st.l += l;
                        st.d += d;
                        st.events += 1;
                        if rk == 1 {
                            champ = k;
                            st.titles += 1;
                        } else if rk == 2 {
                            runner = k;
                            st.finals += 1;
                        }
                    }
                }
            }
            if !champ.is_empty() {
                event_logs.push((fname, "巡迴循環聯賽", format!("🏆 `{}` ｜ 🥈 `{}`", champ, runner)));
            }
        } else if fname.starts_with("swiss_") {
            let mut in_lb = false;
            let mut champ = String::new();
            let mut runner = String::new();
            for ln in text.lines() {
                let s = ln.trim();
                if s.starts_with("--- 瑞士制最終積分榜") {
                    in_lb = true;
                    continue;
                }
                if in_lb && (s.starts_with("🏆") || s.starts_with("=== ") || s.is_empty()) {
                    if !champ.is_empty() {
                        break;
                    }
                    continue;
                }
                if in_lb {
                    if let Some((rk_s, rest)) = s.split_once('.') {
                        if let Ok(rk) = rk_s.trim().parse::<usize>() {
                            let cols: Vec<&str> = rest.split('|').collect();
                            if cols.len() >= 3 {
                                let k = norm_key(cols[0]);
                                let rec_nums: Vec<u32> = cols[2]
                                    .split(['-', '(', ')'])
                                    .filter_map(|t| t.trim().trim_end_matches(['W', 'L', 'D']).parse::<u32>().ok())
                                    .collect();
                                if rec_nums.len() >= 3 {
                                    let (w, l, d) = (rec_nums[0], rec_nums[1], rec_nums[2]);
                                    let rpts = if rk >= 1 && rk <= SWISS_RANK_PTS.len() {
                                        SWISS_RANK_PTS[rk - 1]
                                    } else {
                                        45
                                    };
                                    let tot = rpts + w * 10;
                                    let st = stats.entry(k.clone()).or_default();
                                    st.pts += tot;
                                    st.sw_pts += tot;
                                    st.w += w;
                                    st.l += l;
                                    st.d += d;
                                    st.events += 1;
                                    if rk == 1 {
                                        champ = k;
                                        st.titles += 1;
                                    } else if rk == 2 {
                                        runner = k;
                                        st.finals += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !champ.is_empty() {
                event_logs.push((fname, "瑞士制正式賽", format!("🏆 `{}` ｜ 🥈 `{}`", champ, runner)));
            }
        }
    }

    (stats, event_logs)
}
