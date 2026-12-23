//! AI Roster & Evolvable Configurations.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone)]
pub struct AiEntry {
    pub key: &'static str,
    pub name: &'static str,
    pub rel_bin: &'static str,
    pub mode: &'static str, // "star1", "star2", or ""
    pub is_random: bool,
}

#[derive(Clone)]
pub struct CustomAi {
    pub key: String,
    pub name: String,
    pub bin: String,  // relative to base_dir or absolute path
    pub mode: String, // "star1", "star2", "star0", or ""
}

impl CustomAi {
    pub fn to_cmd(&self, base_dir: &Path, time_ms: u32) -> AiCmd {
        let p = Path::new(&self.bin);
        let bin = if p.is_absolute() {
            p.to_path_buf()
        } else {
            base_dir.join(p)
        };
        let mut args = Vec::new();
        if !self.mode.is_empty() {
            args.push(self.mode.clone());
        }
        args.push(time_ms.to_string());
        AiCmd { bin, args }
    }

    pub fn exists(&self, base_dir: &Path) -> bool {
        let p = Path::new(&self.bin);
        if p.is_absolute() {
            p.exists()
        } else {
            base_dir.join(p).exists()
        }
    }
}

pub fn load_custom_ais(base_dir: &Path) -> Vec<CustomAi> {
    let path = base_dir.join("custom_ais.json");
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(serde_json::Value::Array(arr)) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    arr.into_iter()
        .filter_map(|v| {
            Some(CustomAi {
                key: v["key"].as_str()?.to_string(),
                name: v["name"].as_str().unwrap_or("").to_string(),
                bin: v["bin"].as_str()?.to_string(),
                mode: v["mode"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect()
}

pub fn save_custom_ais(base_dir: &Path, list: &[CustomAi]) -> std::io::Result<()> {
    let arr: Vec<serde_json::Value> = list
        .iter()
        .map(|a| {
            serde_json::json!({
                "key": a.key,
                "name": a.name,
                "bin": a.bin,
                "mode": a.mode,
            })
        })
        .collect();
    let content = serde_json::to_string_pretty(&arr).unwrap_or_else(|_| "[]".into());
    fs::write(base_dir.join("custom_ais.json"), content)
}

pub const ROSTER: &[AiEntry] = &[
    AiEntry { key: "v0", name: "v0 初始基準版 (Star1)", rel_bin: "v0_初始版/final_v0_ai", mode: "star1", is_random: false },
    AiEntry { key: "v1", name: "v1 平衡進化版 (正式版)", rel_bin: "final_ai", mode: "star1", is_random: false },
    AiEntry { key: "v2", name: "v2 激進紅鬼流 (Star1)", rel_bin: "v2_激進型/final_v2_ai", mode: "star1", is_random: false },
    AiEntry { key: "v3", name: "v3 反制防守盾 (Star1)", rel_bin: "v3_反制激進防守型/final_v3_def_ai", mode: "star1", is_random: false },
    AiEntry { key: "v4", name: "v4 終極版 (Star2)", rel_bin: "v4_終極版/final_v4_ai", mode: "star2", is_random: false },
    AiEntry { key: "v5", name: "v5 最強綜合版 (Star1)", rel_bin: "v5_最強綜合版/final_v5_ai", mode: "star1", is_random: false },
    AiEntry { key: "v6", name: "v6 UCT 進化版 (HW2)", rel_bin: "v6_UCT進化版/final_v6_ai", mode: "", is_random: false },
    AiEntry { key: "v7", name: "v7 行為推理版 (Star1+自適應貝氏推理)", rel_bin: "v7_行為推理版/final_v7_ai", mode: "star1", is_random: false },
    AiEntry { key: "v8", name: "v8 動態策略版 (Star1+貝氏推理+策略切換)", rel_bin: "v8_動態策略版/final_v8_ai", mode: "star1", is_random: false },
    AiEntry { key: "v8-b", name: "v8-b 開局庫版 (Star1+OpeningBook v2)", rel_bin: "v8-b_開局庫版/final_v8_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v8-c", name: "v8-c S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "v8-c_S級開局庫版/final_v8_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v9", name: "v9 完全體進化版 (Star1+退縮推理+動態配時)", rel_bin: "v9_完全體進化版/final_v9_ai", mode: "star1", is_random: false },
    AiEntry { key: "v9-b", name: "v9-b 開局庫版 (Star1+OpeningBook v2)", rel_bin: "v9-b_開局庫版/final_v9_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v9-c", name: "v9-c S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "v9-c_S級開局庫版/final_v9_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v10", name: "v10 終極進化版 (Star1+閃避推理+History+Aspiration)", rel_bin: "v10_終極進化版/final_v10_ai", mode: "star1", is_random: false },
    AiEntry { key: "v10-b", name: "v10-b 開局庫版 (Star1+OpeningBook v2)", rel_bin: "v10-b_開局庫版/final_v10_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v10-c", name: "v10-c S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "v10-c_S級開局庫版/final_v10_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v11", name: "v11 CPW+PVS 強化版 (PVS-LMR+CounterMove+TTAging)", rel_bin: "v11_CPW強化版/final_v11_ai", mode: "star1", is_random: false },
    AiEntry { key: "v11-b", name: "v11-b 開局庫版 (Star1+OpeningBook v2)", rel_bin: "v11-b_開局庫版/final_v11_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v11-c", name: "v11-c S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "v11-c_S級開局庫版/final_v11_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v12", name: "v12 PV 搜尋進化版 (PVS-LMR+Aspiration+PV Ordering)", rel_bin: "v12_PV搜尋進化版/final_v12_ai", mode: "star1", is_random: false },
    AiEntry { key: "v12-b", name: "v12-b 開局庫版 (Star1+OpeningBook v2)", rel_bin: "v12-b_開局庫版/final_v12_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v12-c", name: "v12-c S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "v12-c_S級開局庫版/final_v12_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v13", name: "v13 戰術穩定版 (Adaptive Root PVS+PV Ordering+Escape Guard)", rel_bin: "v13_戰術穩定版/final_v13_ai", mode: "star1", is_random: false },
    AiEntry { key: "v13-b", name: "v13-b 開局庫版 (Star1+OpeningBook v2)", rel_bin: "v13-b_開局庫版/final_v13_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v14(uctv2)", name: "v14(uctv2) 純 MCTS 最強版 (PUCT-RAVE+貝氏加權)", rel_bin: "v14_uctv2/v14_uctv2_ai", mode: "", is_random: false },
    AiEntry { key: "v14-b", name: "v14-b 開局庫版 (PUCT-RAVE+OpeningBook v2)", rel_bin: "v14-b_開局庫版/v14_b_uctv2_ai", mode: "", is_random: false },
    AiEntry { key: "v14-c", name: "v14-c S級開局庫版 (PUCT-RAVE+OpeningBook v3)", rel_bin: "v14-c_S級開局庫版/v14_c_uctv2_ai", mode: "", is_random: false },
    AiEntry { key: "v15", name: "v15 CPW 完全體 (OpeningBook v2+45s動態控時)", rel_bin: "v15_CPW完全體/final_v15_ai", mode: "star1", is_random: false },
    AiEntry { key: "v15-a", name: "v15-a 舊版 (無開局庫/含ABCD)", rel_bin: "v15-a_舊版/final_v15_a_ai", mode: "star1", is_random: false },
    AiEntry { key: "v15-b", name: "v15-b S級開局庫版 (Book v3+retreat0.40+45s)", rel_bin: "v15-b_S級開局庫版/final_v15_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v16", name: "v16 UCT-CPW 完全體 (PUCT+ProgWiden+ProgBias)", rel_bin: "v16_UCT完全體/v16_uct_ai", mode: "", is_random: false },
    AiEntry { key: "v16-b", name: "v16-b 開局庫版 (UCT-CPW+OpeningBook v2)", rel_bin: "v16-b_開局庫版/v16_b_uct_ai", mode: "", is_random: false },
    AiEntry { key: "v16-c", name: "v16-c S級開局庫版 (UCT-CPW+OpeningBook v3)", rel_bin: "v16-c_S級開局庫版/v16_c_uct_ai", mode: "", is_random: false },
    AiEntry { key: "v17", name: "v17 S級開局庫版 (原v13-c, OpeningBook v3)", rel_bin: "v17_S級開局庫版/final_v17_ai", mode: "star1", is_random: false },
    AiEntry { key: "uct", name: "HW2 UCT", rel_bin: "hw2_ai", mode: "", is_random: false },
    AiEntry { key: "random", name: "官方 Random 範本", rel_bin: "random_ai", mode: "", is_random: true },
];

pub fn find_ai(input: &str) -> Option<(usize, &'static AiEntry)> {
    let s = input.trim().to_lowercase();
    if let Ok(n) = s.parse::<usize>() {
        if n >= 1 && n <= ROSTER.len() {
            return Some((n - 1, &ROSTER[n - 1]));
        }
    }
    let normalized = match s.as_str() {
        "v14" | "uctv2" => "v14(uctv2)",
        "hw2" => "uct",
        _ => s.as_str(),
    };
    ROSTER
        .iter()
        .enumerate()
        .find(|(_, e)| e.key == normalized)
}

#[derive(Clone)]
pub struct AiCmd {
    pub bin: PathBuf,
    pub args: Vec<String>,
}

impl AiCmd {
    pub fn from_entry(base_dir: &Path, entry: &AiEntry, time_ms: u32, weights: Option<&[f64]>, fmt_fn: Option<fn(&[f64]) -> String>) -> Self {
        let bin = base_dir.join(entry.rel_bin);
        let mut args = Vec::new();
        if !entry.is_random {
            if !entry.mode.is_empty() {
                args.push(entry.mode.to_string());
            }
            args.push(time_ms.to_string());
            if let (Some(w), Some(f)) = (weights, fmt_fn) {
                args.push("--weights".to_string());
                args.push(f(w));
            }
        }
        Self { bin, args }
    }
}

pub fn norm_key(name: &str) -> String {
    let first = name.split_whitespace().next().unwrap_or("").to_lowercase();
    if first.starts_with("v14") {
        "v14(uctv2)".to_string()
    } else if first == "hw2" {
        "uct".to_string()
    } else if first == "官方" {
        "random".to_string()
    } else {
        first
    }
}

/// Evolvable AI specification (supports `--weights` + JSON + optional `.cpp` writeback).
pub struct EvolvableSpec {
    pub key: &'static str,
    pub rel_cpp: &'static str,
    pub rel_bin: &'static str,
    pub rel_json: &'static str,
    pub mode: &'static str,
    pub is_uct: bool,
    pub names: &'static [&'static str],
    pub defaults: &'static [f64],
}

pub const STAR_NAMES_21: &[&str] = &[
    "blue1", "blue2", "blue3", "red1", "red2", "red3",
    "dist_w", "threat_w", "corner1", "opp_corner1",
    "self_red1", "self_red2", "self_red3", "red_adv_w", "red_corner_w", "red_adj_w",
    "offer_bias", "front_bias", "adv_bias", "retreat_bias", "evade_bias",
];

pub const UCT_NAMES_13: &[&str] = &[
    "ucb_c", "value_scale",
    "blue2", "red2", "red3", "dist_w", "threat_w", "corner1", "opp_corner1",
    "offer_bias", "front_bias", "adv_bias", "retreat_bias",
];

pub const V15_DEF: &[f64] = &[
    199.6, 767.8, 948.4, 63.4, 352.6, 1429.6,
    38.1, 74.7, 283.3, 273.7,
    166.3, 377.9, 978.3, 29.2, 21.0, 44.1,
    1.20, 1.08, 0.27, 0.70, 0.02,
];

pub const V13_DEF: &[f64] = &[
    199.6, 767.8, 948.4, 63.4, 352.6, 1429.6,
    38.1, 74.7, 283.3, 273.7,
    166.3, 377.9, 978.3, 29.2, 21.0, 44.1,
    1.20, 1.08, 0.27, 0.40, 0.02,
];

pub const V16_DEF: &[f64] = &[
    1.40, 550.0,
    767.8, 352.6, 1429.6, 38.1, 74.7, 283.3, 273.7,
    1.20, 1.08, 0.27, 0.40,
];

pub const V14_DEF: &[f64] = &[
    1.40, 550.0,
    767.8, 352.6, 1429.6, 38.1, 74.7, 283.3, 273.7,
    1.20, 1.08, 0.27, 0.40,
];

pub const STAR_NAMES_20: &[&str] = &[
    "blue1", "blue2", "blue3", "red1", "red2", "red3",
    "dist_w", "threat_w", "corner1", "opp_corner1",
    "self_red1", "self_red2", "self_red3", "red_adv_w", "red_corner_w", "red_adj_w",
    "offer_bias", "front_bias", "adv_bias", "retreat_bias",
];

pub const STAR_NAMES_19: &[&str] = &[
    "blue1", "blue2", "blue3", "red1", "red2", "red3",
    "dist_w", "threat_w", "corner1", "opp_corner1",
    "self_red1", "self_red2", "self_red3", "red_adv_w", "red_corner_w", "red_adj_w",
    "offer_bias", "front_bias", "adv_bias",
];

pub const STAR_NAMES_16: &[&str] = &[
    "blue1", "blue2", "blue3", "red1", "red2", "red3",
    "dist_w", "threat_w", "corner1", "opp_corner1",
    "self_red1", "self_red2", "self_red3", "red_adv_w", "red_corner_w", "red_adj_w",
];

pub const STAR_20_DEF: &[f64] = &[
    199.6, 767.8, 948.4, 63.4, 352.6, 1429.6,
    38.1, 74.7, 283.3, 273.7,
    166.3, 377.9, 978.3, 29.2, 21.0, 44.1,
    1.20, 1.08, 0.27, 0.40,
];
pub const STAR_19_DEF: &[f64] = &[
    199.6, 767.8, 948.4, 63.4, 352.6, 1429.6,
    38.1, 74.7, 283.3, 273.7,
    166.3, 377.9, 978.3, 29.2, 21.0, 44.1,
    1.20, 1.08, 0.27,
];
pub const STAR_16_DEF: &[f64] = &[
    199.6, 767.8, 948.4, 63.4, 352.6, 1429.6,
    38.1, 74.7, 283.3, 273.7,
    166.3, 377.9, 978.3, 29.2, 21.0, 44.1,
];

pub const EVOLVABLES: &[EvolvableSpec] = &[
    EvolvableSpec {
        key: "v15",
        rel_cpp: "v15_CPW完全體/final_v15.cpp",
        rel_bin: "v15_CPW完全體/final_v15_ai",
        rel_json: "v15_CPW完全體/best_weights_v15.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V15_DEF,
    },
    EvolvableSpec {
        key: "v15-a",
        rel_cpp: "v15-a_舊版/final_v15_a.cpp",
        rel_bin: "v15-a_舊版/final_v15_a_ai",
        rel_json: "v15-a_舊版/best_weights_v15_a.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V15_DEF,
    },
    EvolvableSpec {
        key: "v16",
        rel_cpp: "v16_UCT完全體/v16_uct_cpw.cpp",
        rel_bin: "v16_UCT完全體/v16_uct_ai",
        rel_json: "v16_UCT完全體/best_weights_v16.json",
        mode: "",
        is_uct: true,
        names: UCT_NAMES_13,
        defaults: V16_DEF,
    },
    EvolvableSpec {
        key: "v14",
        rel_cpp: "v14_uctv2/v14_uctv2.cpp",
        rel_bin: "v14_uctv2/v14_uctv2_ai",
        rel_json: "v14_uctv2/best_weights_v14.json",
        mode: "",
        is_uct: true,
        names: UCT_NAMES_13,
        defaults: V14_DEF,
    },
    EvolvableSpec {
        key: "v13",
        rel_cpp: "v13_戰術穩定版/final_v13.cpp",
        rel_bin: "v13_戰術穩定版/final_v13_ai",
        rel_json: "v13_戰術穩定版/best_weights_v13.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V13_DEF,
    },
    EvolvableSpec {
        key: "v12",
        rel_cpp: "v12_PV搜尋進化版/final_v12.cpp",
        rel_bin: "v12_PV搜尋進化版/final_v12_ai",
        rel_json: "v12_PV搜尋進化版/best_weights_v12.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V13_DEF,
    },
    EvolvableSpec {
        key: "v11",
        rel_cpp: "v11_CPW強化版/final_v11.cpp",
        rel_bin: "v11_CPW強化版/final_v11_ai",
        rel_json: "v11_CPW強化版/best_weights_v11.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V13_DEF,
    },
    EvolvableSpec {
        key: "v10",
        rel_cpp: "v10_終極進化版/final_v10.cpp",
        rel_bin: "v10_終極進化版/final_v10_ai",
        rel_json: "v10_終極進化版/best_weights_v10.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V13_DEF,
    },
    EvolvableSpec {
        key: "v9",
        rel_cpp: "v9_完全體進化版/final_v9.cpp",
        rel_bin: "v9_完全體進化版/final_v9_ai",
        rel_json: "v9_完全體進化版/best_weights_v9.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_20,
        defaults: STAR_20_DEF,
    },
    EvolvableSpec {
        key: "v8",
        rel_cpp: "v8_動態策略版/final_v8.cpp",
        rel_bin: "v8_動態策略版/final_v8_ai",
        rel_json: "v8_動態策略版/best_weights_v8.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_19,
        defaults: STAR_19_DEF,
    },
    EvolvableSpec {
        key: "v7",
        rel_cpp: "v7_行為推理版/final_v7.cpp",
        rel_bin: "v7_行為推理版/final_v7_ai",
        rel_json: "v7_行為推理版/best_weights_v7.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_19,
        defaults: STAR_19_DEF,
    },
    EvolvableSpec {
        key: "v5",
        rel_cpp: "v5_最強綜合版/final_v5.cpp",
        rel_bin: "v5_最強綜合版/final_v5_ai",
        rel_json: "v5_最強綜合版/best_weights_v5.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_16,
        defaults: STAR_16_DEF,
    },
    EvolvableSpec {
        key: "v4",
        rel_cpp: "v4_終極版/final_v4.cpp",
        rel_bin: "v4_終極版/final_v4_ai",
        rel_json: "v4_終極版/best_weights_v4.json",
        mode: "star2",
        is_uct: false,
        names: STAR_NAMES_16,
        defaults: STAR_16_DEF,
    },
    EvolvableSpec {
        key: "v2",
        rel_cpp: "v2_激進型/final_v2.cpp",
        rel_bin: "v2_激進型/final_v2_ai",
        rel_json: "v2_激進型/best_weights_v2.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_16,
        defaults: STAR_16_DEF,
    },
];

pub fn find_evolvable(key: &str) -> Option<&'static EvolvableSpec> {
    let k = key.trim().to_lowercase();
    let k = if k == "v14(uctv2)" || k == "uctv2" { "v14" } else { k.as_str() };
    EVOLVABLES.iter().find(|e| e.key == k)
}

pub fn format_weights(spec: &EvolvableSpec, w: &[f64]) -> String {
    w.iter()
        .enumerate()
        .map(|(i, v)| {
            if spec.is_uct {
                if i == 0 || i >= 9 {
                    format!("{:.2}", v)
                } else {
                    format!("{:.1}", v)
                }
            } else if i < 16 {
                format!("{:.1}", v)
            } else {
                format!("{:.2}", v)
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub fn build_evolvable_cmd(base_dir: &Path, spec: &EvolvableSpec, w: &[f64], time_ms: u32) -> AiCmd {
    let mut args = Vec::new();
    if !spec.mode.is_empty() {
        args.push(spec.mode.to_string());
    }
    args.push(time_ms.to_string());
    args.push("--weights".to_string());
    args.push(format_weights(spec, w));
    AiCmd {
        bin: base_dir.join(spec.rel_bin),
        args,
    }
}

/// Minimal parser for `"champion": [num, num, ...]` in existing best_weights_*.json files.
pub fn load_champion_weights(base_dir: &Path, spec: &EvolvableSpec) -> Vec<f64> {
    let path = base_dir.join(spec.rel_json);
    if let Ok(text) = fs::read_to_string(&path) {
        if let Some(pos) = text.find("\"champion\"") {
            if let Some(open) = text[pos..].find('[') {
                let start = pos + open + 1;
                if let Some(close) = text[start..].find(']') {
                    let slice = &text[start..start + close];
                    let parsed: Vec<f64> = slice
                        .split(',')
                        .filter_map(|s| s.trim().parse::<f64>().ok())
                        .collect();
                    if parsed.len() == spec.defaults.len() {
                        return parsed;
                    }
                }
            }
        }
    }
    spec.defaults.to_vec()
}

pub fn save_champion_weights(base_dir: &Path, spec: &EvolvableSpec, w: &[f64], note: &str) -> std::io::Result<()> {
    let json_path = base_dir.join(spec.rel_json);
    let names_json = spec
        .names
        .iter()
        .map(|n| format!("\"{}\"", n))
        .collect::<Vec<_>>()
        .join(", ");
    let base_json = format_weights(spec, spec.defaults);
    let champ_json = format_weights(spec, w);
    let safe_note = note.replace('"', "'");
    let content = format!(
        "{{\n  \"version\": \"{}\",\n  \"names\": [{}],\n  \"baseline\": [{}],\n  \"champion\": [{}],\n  \"note\": \"{}\"\n}}\n",
        spec.key, names_json, base_json, champ_json, safe_note
    );
    fs::write(&json_path, content)?;

    // Also update defaults inside .cpp when the pattern `double <name> = <num>;` matches.
    let cpp_path = base_dir.join(spec.rel_cpp);
    if let Ok(mut code) = fs::read_to_string(&cpp_path) {
        let mut changed = false;
        for (i, (&name, &val)) in spec.names.iter().zip(w.iter()).enumerate() {
            let formatted = if spec.is_uct {
                if i == 0 || i >= 9 { format!("{:.2}", val) } else { format!("{:.1}", val) }
            } else if i < 16 {
                format!("{:.1}", val)
            } else {
                format!("{:.2}", val)
            };
            if let Some(updated) = replace_cpp_double_decl(&code, name, &formatted) {
                code = updated;
                changed = true;
            }
        }
        if changed {
            fs::write(&cpp_path, code)?;
            let bin_path = base_dir.join(spec.rel_bin);
            let status = Command::new("g++")
                .args(["-std=c++11", "-O2", "-Wall", "-Wextra", "-o"])
                .arg(&bin_path)
                .arg(&cpp_path)
                .status();
            match status {
                Ok(s) if s.success() => println!("  [編譯成功] {}", bin_path.display()),
                Ok(s) => eprintln!("  [編譯警告/失敗] status={}", s),
                Err(e) => eprintln!("  [無法呼叫 g++] {}", e),
            }
        }
    }
    Ok(())
}

fn replace_cpp_double_decl(code: &str, name: &str, new_val: &str) -> Option<String> {
    let needle = format!("double {} = ", name);
    let idx = code.find(&needle)?;
    let val_start = idx + needle.len();
    let rest = &code[val_start..];
    let semi = rest.find(';')?;
    let old_val = rest[..semi].trim();
    if !old_val.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-') || old_val.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(code.len() + 8);
    out.push_str(&code[..val_start]);
    out.push_str(new_val);
    out.push_str(&rest[semi..]);
    Some(out)
}
