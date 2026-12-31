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
    AiEntry { key: "v0", name: "v0 初始基準版 (Star1)", rel_bin: "ai_versions/v0_初始版/final_v0_ai", mode: "star1", is_random: false },
    AiEntry { key: "v1", name: "v1 平衡進化版 (正式版)", rel_bin: "final_ai", mode: "star1", is_random: false },
    AiEntry { key: "v2", name: "v2 激進紅鬼流 (Star1)", rel_bin: "ai_versions/v2_激進型/final_v2_ai", mode: "star1", is_random: false },
    AiEntry { key: "v3", name: "v3 反制防守盾 (Star1)", rel_bin: "ai_versions/v3_反制激進防守型/final_v3_def_ai", mode: "star1", is_random: false },
    AiEntry { key: "v4", name: "v4 終極版 (Star2)", rel_bin: "ai_versions/v4_終極版/final_v4_ai", mode: "star2", is_random: false },
    AiEntry { key: "v5", name: "v5 最強綜合版 (Star1)", rel_bin: "ai_versions/v5_最強綜合版/final_v5_ai", mode: "star1", is_random: false },
    AiEntry { key: "v6", name: "v6 UCT 進化版 (HW2)", rel_bin: "ai_versions/v6_UCT進化版/final_v6_ai", mode: "", is_random: false },
    AiEntry { key: "v7", name: "v7 行為推理版 (Star1+自適應貝氏推理)", rel_bin: "ai_versions/v7_行為推理版/final_v7_ai", mode: "star1", is_random: false },
    AiEntry { key: "v8", name: "v8 動態策略版 (Star1+貝氏推理+策略切換)", rel_bin: "ai_versions/v8_動態策略版/final_v8_ai", mode: "star1", is_random: false },
    AiEntry { key: "v8-v2", name: "v8-v2 開局庫版 (Star1+OpeningBook v2)", rel_bin: "ai_versions/v8-b_開局庫版/final_v8_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v8-v3", name: "v8-v3 S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "ai_versions/v8-c_S級開局庫版/final_v8_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v9", name: "v9 完全體進化版 (Star1+退縮推理+動態配時)", rel_bin: "ai_versions/v9_完全體進化版/final_v9_ai", mode: "star1", is_random: false },
    AiEntry { key: "v9-v2", name: "v9-v2 開局庫版 (Star1+OpeningBook v2)", rel_bin: "ai_versions/v9-b_開局庫版/final_v9_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v9-v3", name: "v9-v3 S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "ai_versions/v9-c_S級開局庫版/final_v9_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v10", name: "v10 終極進化版 (Star1+閃避推理+History+Aspiration)", rel_bin: "ai_versions/v10_終極進化版/final_v10_ai", mode: "star1", is_random: false },
    AiEntry { key: "v10-v2", name: "v10-v2 開局庫版 (Star1+OpeningBook v2)", rel_bin: "ai_versions/v10-b_開局庫版/final_v10_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v10-v3", name: "v10-v3 S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "ai_versions/v10-c_S級開局庫版/final_v10_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v10-v4", name: "v10-v4 精選開局庫版 (OpeningBook v4)", rel_bin: "ai_versions/v10-d_精選開局庫版/final_v10_d_ai", mode: "star1", is_random: false },
    AiEntry { key: "v11", name: "v11 CPW+PVS 強化版 (PVS-LMR+CounterMove+TTAging)", rel_bin: "ai_versions/v11_CPW強化版/final_v11_ai", mode: "star1", is_random: false },
    AiEntry { key: "v11-v2", name: "v11-v2 開局庫版 (Star1+OpeningBook v2)", rel_bin: "ai_versions/v11-b_開局庫版/final_v11_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v11-v3", name: "v11-v3 S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "ai_versions/v11-c_S級開局庫版/final_v11_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v11-v4", name: "v11-v4 精選開局庫版 (OpeningBook v4)", rel_bin: "ai_versions/v11-v4_精選開局庫版/final_v11_v4_ai", mode: "star1", is_random: false },
    AiEntry { key: "v12", name: "v12 PV 搜尋進化版 (PVS-LMR+Aspiration+PV Ordering)", rel_bin: "ai_versions/v12_PV搜尋進化版/final_v12_ai", mode: "star1", is_random: false },
    AiEntry { key: "v12-v2", name: "v12-v2 開局庫版 (Star1+OpeningBook v2)", rel_bin: "ai_versions/v12-b_開局庫版/final_v12_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v12-v3", name: "v12-v3 S級開局庫版 (Star1+OpeningBook v3)", rel_bin: "ai_versions/v12-c_S級開局庫版/final_v12_c_ai", mode: "star1", is_random: false },
    AiEntry { key: "v12-v4", name: "v12-v4 精選開局庫版 (OpeningBook v4)", rel_bin: "ai_versions/v12-v4_精選開局庫版/final_v12_v4_ai", mode: "star1", is_random: false },
    AiEntry { key: "v13", name: "v13 戰術穩定版 (Adaptive Root PVS+PV Ordering+Escape Guard)", rel_bin: "ai_versions/v13_戰術穩定版/final_v13_ai", mode: "star1", is_random: false },
    AiEntry { key: "v13-v2", name: "v13-v2 開局庫版 (Star1+OpeningBook v2)", rel_bin: "ai_versions/v13-b_開局庫版/final_v13_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v13-v4", name: "v13-v4 精選開局庫版 (OpeningBook v4)", rel_bin: "ai_versions/v13-d_精選開局庫版/final_v13_d_ai", mode: "star1", is_random: false },
    AiEntry { key: "v14(uctv2)", name: "v14(uctv2) 純 MCTS 最強版 (PUCT-RAVE+貝氏加權)", rel_bin: "ai_versions/v14_uctv2/v14_uctv2_ai", mode: "", is_random: false },
    AiEntry { key: "v14-v2", name: "v14-v2 開局庫版 (PUCT-RAVE+OpeningBook v2)", rel_bin: "ai_versions/v14-b_開局庫版/v14_b_uctv2_ai", mode: "", is_random: false },
    AiEntry { key: "v14-v3", name: "v14-v3 S級開局庫版 (PUCT-RAVE+OpeningBook v3)", rel_bin: "ai_versions/v14-c_S級開局庫版/v14_c_uctv2_ai", mode: "", is_random: false },
    AiEntry { key: "v14-v4", name: "v14-v4 精選開局庫版 (PUCT-RAVE+OpeningBook v4)", rel_bin: "ai_versions/v14-v4_精選開局庫版/v14_v4_uctv2_ai", mode: "", is_random: false },
    AiEntry { key: "v15", name: "v15 CPW 完全體 (OpeningBook v2+45s動態控時)", rel_bin: "ai_versions/v15_CPW完全體/final_v15_ai", mode: "star1", is_random: false },
    AiEntry { key: "v15-a", name: "v15-a 舊版 (無開局庫/含ABCD)", rel_bin: "ai_versions/v15-a_舊版/final_v15_a_ai", mode: "star1", is_random: false },
    AiEntry { key: "v15-v3", name: "v15-v3 S級開局庫版 (Book v3+v10權重+45s)", rel_bin: "ai_versions/v15-b_S級開局庫版/final_v15_b_ai", mode: "star1", is_random: false },
    AiEntry { key: "v15-v4", name: "v15-v4 精選開局庫版 (Book v4+v10權重+45s)", rel_bin: "ai_versions/v15-v4_精選開局庫版/final_v15_v4_ai", mode: "star1", is_random: false },
    AiEntry { key: "v16", name: "v16 UCT-CPW 完全體 (PUCT+ProgWiden+ProgBias)", rel_bin: "ai_versions/v16_UCT完全體/v16_uct_ai", mode: "", is_random: false },
    AiEntry { key: "v16-v2", name: "v16-v2 開局庫版 (UCT-CPW+OpeningBook v2)", rel_bin: "ai_versions/v16-b_開局庫版/v16_b_uct_ai", mode: "", is_random: false },
    AiEntry { key: "v16-v3", name: "v16-v3 S級開局庫版 (UCT-CPW+OpeningBook v3)", rel_bin: "ai_versions/v16-c_S級開局庫版/v16_c_uct_ai", mode: "", is_random: false },
    AiEntry { key: "v16-v4", name: "v16-v4 精選開局庫版 (UCT-CPW+OpeningBook v4)", rel_bin: "ai_versions/v16-v4_精選開局庫版/v16_v4_uct_ai", mode: "", is_random: false },
    AiEntry { key: "v17", name: "v17 S級開局庫版 (v10權重+Book v3)", rel_bin: "ai_versions/v17_S級開局庫版/final_v17_ai", mode: "star1", is_random: false },
    AiEntry { key: "v18", name: "v18 佈陣推理版 (70佈陣聯合貝氏+跨局記憶+Book v4)", rel_bin: "ai_versions/v18_佈陣推理版/final_v18_ai", mode: "star1", is_random: false },
    AiEntry { key: "v19-v4", name: "v19-v4 合體冠軍版 (v15深搜+v10-v4權重+Book v4+45s)", rel_bin: "ai_versions/v19_合體冠軍版/final_v19_ai", mode: "star1", is_random: false },
    AiEntry { key: "v19-esc", name: "v19-esc 閃電逃脫流 (BDEG/BCEF/ADEH+衝刺權重)", rel_bin: "ai_versions/v19-esc_閃電逃脫版/final_v19_esc_ai", mode: "star1", is_random: false },
    AiEntry { key: "v19-trap", name: "v19-trap 紅鬼陷阱流 (ABEF/CDGH+誘殺權重)", rel_bin: "ai_versions/v19-trap_紅鬼陷阱版/final_v19_trap_ai", mode: "star1", is_random: false },
    AiEntry { key: "v19-fix", name: "v19-fix 實戰修正版 (降逼吃紅鬼+強防守+ABEF/BDEG/CDGH)", rel_bin: "ai_versions/v19-fix_實戰修正版/final_v19_fix_ai", mode: "star1", is_random: false },
    AiEntry { key: "v19-tanh", name: "v19-tanh 有界估值版 (900×tanh+Contact+Turn)", rel_bin: "ai_versions/v19-tanh_有界估值版/final_v19_tanh_ai", mode: "star1", is_random: false },
    AiEntry { key: "v20-trap", name: "v20-trap 雙流派 (初始TRAP, 輸和切ESC)", rel_bin: "ai_versions/v20_雙流派自適應版/final_v20_ai", mode: "star1", is_random: false },
    AiEntry { key: "v20-esc", name: "v20-esc 雙流派 (初始ESC, 輸和切TRAP)", rel_bin: "ai_versions/v20_雙流派自適應版/final_v20_esc_ai", mode: "star1", is_random: false },
    AiEntry { key: "v21", name: "v21 空白探索版 (零先驗RL自我學習+UCB1開局)", rel_bin: "ai_versions/v21_空白探索版/final_v21_ai", mode: "", is_random: false },
    AiEntry { key: "v22", name: "v22 自主湧現版 (PPO神經網路自我對弈)", rel_bin: "ai_versions/v22_自主湧現版/final_v22_ai", mode: "", is_random: false },
    AiEntry { key: "v22-a", name: "v22-a 自主湧現雙雄 A (與 v22-b 互打演化)", rel_bin: "ai_versions/v22_自主湧現版/final_v22_a_ai", mode: "", is_random: false },
    AiEntry { key: "v22-b", name: "v22-b 自主湧現雙雄 B (與 v22-a 互打演化)", rel_bin: "ai_versions/v22_自主湧現版/final_v22_b_ai", mode: "", is_random: false },
    AiEntry { key: "v22-az", name: "v22-az AlphaZero 搜尋版 (v22-b大腦+2層期望搜尋)", rel_bin: "ai_versions/v22_自主湧現版/final_v22_az_ai", mode: "", is_random: false },
    AiEntry { key: "v50-final", name: "v50-final (Star1+3模型貝氏+4子殘局庫)", rel_bin: "ai_versions/v50/bin/final_ai", mode: "", is_random: false },
    AiEntry { key: "v50-hw2", name: "v50-hw2 (SO-ISMCTS+3模型貝氏+4子殘局庫)", rel_bin: "ai_versions/v50/bin/hw2_ai", mode: "", is_random: false },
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
    match first.as_str() {
        "v8-b" => "v8-v2".into(),
        "v8-c" => "v8-v3".into(),
        "v9-b" => "v9-v2".into(),
        "v9-c" => "v9-v3".into(),
        "v10-b" => "v10-v2".into(),
        "v10-c" => "v10-v3".into(),
        "v10-d" => "v10-v4".into(),
        "v11-b" => "v11-v2".into(),
        "v11-c" => "v11-v3".into(),
        "v12-b" => "v12-v2".into(),
        "v12-c" => "v12-v3".into(),
        "v13-b" => "v13-v2".into(),
        "v13-d" => "v13-v4".into(),
        "v14-b" | "v14-v2" => "v14-v2".into(),
        "v14-c" | "v14-v3" => "v14-v3".into(),
        "v14-v4" => "v14-v4".into(),
        "v15-b" => "v15-v3".into(),
        "v16-b" => "v16-v2".into(),
        "v16-c" => "v16-v3".into(),
        "v17-b" | "v17-v3" => "v17".into(),
        "v19" => "v19-v4".into(),
        "v20" => "v20-trap".into(),
        "hw2" => "uct".into(),
        "官方" => "random".into(),
        s if s.starts_with("v14") => "v14(uctv2)".into(),
        _ => first,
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

pub const V19_ESC_DEF: &[f64] = &[
    184.4, 906.8, 1160.0, 56.1, 406.8, 1407.5,
    42.5, 92.0, 340.0, 272.8,
    182.0, 419.3, 978.3, 35.9, 17.0, 45.8,
    1.20, 1.24, 0.19, 1.45, 0.14,
];

pub const V19_TRAP_DEF: &[f64] = &[
    184.4, 906.8, 1125.4, 56.1, 406.8, 1407.5,
    37.1, 90.3, 319.9, 272.8,
    198.0, 445.0, 978.3, 40.0, 17.0, 54.0,
    1.20, 0.89, 0.19, 1.45, 0.14,
];

pub const V19_DEF: &[f64] = &[
    184.4, 906.8, 1125.4, 56.1, 406.8, 1407.5,
    37.1, 90.3, 319.9, 272.8,
    182.0, 419.3, 978.3, 35.9, 17.0, 45.8,
    1.20, 1.24, 0.19, 1.45, 0.14,
];

pub const V10B_DEF: &[f64] = &[
    193.5, 842.3, 938.4, 61.4, 356.7, 1429.6,
    38.1, 82.7, 274.3, 273.7,
    166.3, 380.9, 978.3, 29.2, 21.0, 44.1,
    1.20, 0.89, 0.14, 1.40, 0.24,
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
        key: "v20-trap",
        rel_cpp: "ai_versions/v20_雙流派自適應版/final_v20.cpp",
        rel_bin: "ai_versions/v20_雙流派自適應版/final_v20_ai",
        rel_json: "ai_versions/v20_雙流派自適應版/best_weights_v20.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V19_TRAP_DEF,
    },
    EvolvableSpec {
        key: "v20-esc",
        rel_cpp: "ai_versions/v20_雙流派自適應版/final_v20_esc.cpp",
        rel_bin: "ai_versions/v20_雙流派自適應版/final_v20_esc_ai",
        rel_json: "ai_versions/v20_雙流派自適應版/best_weights_v20_esc.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V19_ESC_DEF,
    },
    EvolvableSpec {
        key: "v19-v4",
        rel_cpp: "ai_versions/v19_合體冠軍版/final_v19.cpp",
        rel_bin: "ai_versions/v19_合體冠軍版/final_v19_ai",
        rel_json: "ai_versions/v19_合體冠軍版/best_weights_v19.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V19_DEF,
    },
    EvolvableSpec {
        key: "v19-esc",
        rel_cpp: "ai_versions/v19-esc_閃電逃脫版/final_v19_esc.cpp",
        rel_bin: "ai_versions/v19-esc_閃電逃脫版/final_v19_esc_ai",
        rel_json: "ai_versions/v19-esc_閃電逃脫版/best_weights_v19_esc.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V19_ESC_DEF,
    },
    EvolvableSpec {
        key: "v19-trap",
        rel_cpp: "ai_versions/v19-trap_紅鬼陷阱版/final_v19_trap.cpp",
        rel_bin: "ai_versions/v19-trap_紅鬼陷阱版/final_v19_trap_ai",
        rel_json: "ai_versions/v19-trap_紅鬼陷阱版/best_weights_v19_trap.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V19_TRAP_DEF,
    },
    EvolvableSpec {
        key: "v15-v4",
        rel_cpp: "ai_versions/v15-v4_精選開局庫版/final_v15_v4.cpp",
        rel_bin: "ai_versions/v15-v4_精選開局庫版/final_v15_v4_ai",
        rel_json: "ai_versions/v15-v4_精選開局庫版/best_weights_v15_v4.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V10B_DEF,
    },
    EvolvableSpec {
        key: "v10-v4",
        rel_cpp: "ai_versions/v10-d_精選開局庫版/final_v10_d.cpp",
        rel_bin: "ai_versions/v10-d_精選開局庫版/final_v10_d_ai",
        rel_json: "ai_versions/v10-d_精選開局庫版/best_weights_v10_d.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V10B_DEF,
    },
    EvolvableSpec {
        key: "v11-v4",
        rel_cpp: "ai_versions/v11-v4_精選開局庫版/final_v11_v4.cpp",
        rel_bin: "ai_versions/v11-v4_精選開局庫版/final_v11_v4_ai",
        rel_json: "ai_versions/v11-v4_精選開局庫版/best_weights_v11_v4.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V10B_DEF,
    },
    EvolvableSpec {
        key: "v12-v4",
        rel_cpp: "ai_versions/v12-v4_精選開局庫版/final_v12_v4.cpp",
        rel_bin: "ai_versions/v12-v4_精選開局庫版/final_v12_v4_ai",
        rel_json: "ai_versions/v12-v4_精選開局庫版/best_weights_v12_v4.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V10B_DEF,
    },
    EvolvableSpec {
        key: "v13-v4",
        rel_cpp: "ai_versions/v13-d_精選開局庫版/final_v13_d.cpp",
        rel_bin: "ai_versions/v13-d_精選開局庫版/final_v13_d_ai",
        rel_json: "ai_versions/v13-d_精選開局庫版/best_weights_v13_d.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V10B_DEF,
    },
    EvolvableSpec {
        key: "v14-v4",
        rel_cpp: "ai_versions/v14-v4_精選開局庫版/v14_v4_uctv2.cpp",
        rel_bin: "ai_versions/v14-v4_精選開局庫版/v14_v4_uctv2_ai",
        rel_json: "ai_versions/v14-v4_精選開局庫版/best_weights_v14_v4.json",
        mode: "",
        is_uct: true,
        names: UCT_NAMES_13,
        defaults: V14_DEF,
    },
    EvolvableSpec {
        key: "v16-v4",
        rel_cpp: "ai_versions/v16-v4_精選開局庫版/v16_v4_uct_cpw.cpp",
        rel_bin: "ai_versions/v16-v4_精選開局庫版/v16_v4_uct_ai",
        rel_json: "ai_versions/v16-v4_精選開局庫版/best_weights_v16_v4.json",
        mode: "",
        is_uct: true,
        names: UCT_NAMES_13,
        defaults: V16_DEF,
    },
    EvolvableSpec {
        key: "v18",
        rel_cpp: "ai_versions/v18_佈陣推理版/final_v18.cpp",
        rel_bin: "ai_versions/v18_佈陣推理版/final_v18_ai",
        rel_json: "ai_versions/v18_佈陣推理版/best_weights_v18.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V10B_DEF,
    },
    EvolvableSpec {
        key: "v17",
        rel_cpp: "ai_versions/v17_S級開局庫版/final_v17.cpp",
        rel_bin: "ai_versions/v17_S級開局庫版/final_v17_ai",
        rel_json: "ai_versions/v17_S級開局庫版/best_weights_v17.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V10B_DEF,
    },
    EvolvableSpec {
        key: "v15",
        rel_cpp: "ai_versions/v15_CPW完全體/final_v15.cpp",
        rel_bin: "ai_versions/v15_CPW完全體/final_v15_ai",
        rel_json: "ai_versions/v15_CPW完全體/best_weights_v15.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V15_DEF,
    },
    EvolvableSpec {
        key: "v15-a",
        rel_cpp: "ai_versions/v15-a_舊版/final_v15_a.cpp",
        rel_bin: "ai_versions/v15-a_舊版/final_v15_a_ai",
        rel_json: "ai_versions/v15-a_舊版/best_weights_v15_a.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V15_DEF,
    },
    EvolvableSpec {
        key: "v16",
        rel_cpp: "ai_versions/v16_UCT完全體/v16_uct_cpw.cpp",
        rel_bin: "ai_versions/v16_UCT完全體/v16_uct_ai",
        rel_json: "ai_versions/v16_UCT完全體/best_weights_v16.json",
        mode: "",
        is_uct: true,
        names: UCT_NAMES_13,
        defaults: V16_DEF,
    },
    EvolvableSpec {
        key: "v14",
        rel_cpp: "ai_versions/v14_uctv2/v14_uctv2.cpp",
        rel_bin: "ai_versions/v14_uctv2/v14_uctv2_ai",
        rel_json: "ai_versions/v14_uctv2/best_weights_v14.json",
        mode: "",
        is_uct: true,
        names: UCT_NAMES_13,
        defaults: V14_DEF,
    },
    EvolvableSpec {
        key: "v13",
        rel_cpp: "ai_versions/v13_戰術穩定版/final_v13.cpp",
        rel_bin: "ai_versions/v13_戰術穩定版/final_v13_ai",
        rel_json: "ai_versions/v13_戰術穩定版/best_weights_v13.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V13_DEF,
    },
    EvolvableSpec {
        key: "v12",
        rel_cpp: "ai_versions/v12_PV搜尋進化版/final_v12.cpp",
        rel_bin: "ai_versions/v12_PV搜尋進化版/final_v12_ai",
        rel_json: "ai_versions/v12_PV搜尋進化版/best_weights_v12.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V13_DEF,
    },
    EvolvableSpec {
        key: "v11",
        rel_cpp: "ai_versions/v11_CPW強化版/final_v11.cpp",
        rel_bin: "ai_versions/v11_CPW強化版/final_v11_ai",
        rel_json: "ai_versions/v11_CPW強化版/best_weights_v11.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V13_DEF,
    },
    EvolvableSpec {
        key: "v10",
        rel_cpp: "ai_versions/v10_終極進化版/final_v10.cpp",
        rel_bin: "ai_versions/v10_終極進化版/final_v10_ai",
        rel_json: "ai_versions/v10_終極進化版/best_weights_v10.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_21,
        defaults: V13_DEF,
    },
    EvolvableSpec {
        key: "v9",
        rel_cpp: "ai_versions/v9_完全體進化版/final_v9.cpp",
        rel_bin: "ai_versions/v9_完全體進化版/final_v9_ai",
        rel_json: "ai_versions/v9_完全體進化版/best_weights_v9.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_20,
        defaults: STAR_20_DEF,
    },
    EvolvableSpec {
        key: "v8",
        rel_cpp: "ai_versions/v8_動態策略版/final_v8.cpp",
        rel_bin: "ai_versions/v8_動態策略版/final_v8_ai",
        rel_json: "ai_versions/v8_動態策略版/best_weights_v8.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_19,
        defaults: STAR_19_DEF,
    },
    EvolvableSpec {
        key: "v7",
        rel_cpp: "ai_versions/v7_行為推理版/final_v7.cpp",
        rel_bin: "ai_versions/v7_行為推理版/final_v7_ai",
        rel_json: "ai_versions/v7_行為推理版/best_weights_v7.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_19,
        defaults: STAR_19_DEF,
    },
    EvolvableSpec {
        key: "v5",
        rel_cpp: "ai_versions/v5_最強綜合版/final_v5.cpp",
        rel_bin: "ai_versions/v5_最強綜合版/final_v5_ai",
        rel_json: "ai_versions/v5_最強綜合版/best_weights_v5.json",
        mode: "star1",
        is_uct: false,
        names: STAR_NAMES_16,
        defaults: STAR_16_DEF,
    },
    EvolvableSpec {
        key: "v4",
        rel_cpp: "ai_versions/v4_終極版/final_v4.cpp",
        rel_bin: "ai_versions/v4_終極版/final_v4_ai",
        rel_json: "ai_versions/v4_終極版/best_weights_v4.json",
        mode: "star2",
        is_uct: false,
        names: STAR_NAMES_16,
        defaults: STAR_16_DEF,
    },
    EvolvableSpec {
        key: "v2",
        rel_cpp: "ai_versions/v2_激進型/final_v2.cpp",
        rel_bin: "ai_versions/v2_激進型/final_v2_ai",
        rel_json: "ai_versions/v2_激進型/best_weights_v2.json",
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
