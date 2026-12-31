//! Pure Native Rust Desktop GUI using eframe/egui (zero HTTP server, zero 127.0.0.1!).

use crate::analytics::{compute_analytics_json, compute_live_opening_book_json, run_league_cb, run_swiss_cb};
use crate::arena::{count_wld, play_series};
use crate::atp::compute_atp_json;
use crate::evolve::{run_co_evolution_cb, run_fine_tune_cb, run_finetune_co_evolution_cb, run_self_evolution_cb, timestamp_tag};
use crate::nba::{init_nba_from_atp, load_nba_state, run_nba_season_cb, NbaState};
use crate::replay::{list_replay_files, parse_games_json};
use crate::roster::{find_ai, find_evolvable, load_custom_ais, save_custom_ais, AiCmd, CustomAi, EVOLVABLES, ROSTER};
use crate::tournament::run_knockout_cb;
use eframe::egui;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const P2_LABELS: [&str; 8] = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛"];
const INIT_POS: [(i32, i32); 8] = [
    (1, 4), (2, 4), (3, 4), (4, 4),
    (1, 5), (2, 5), (3, 5), (4, 5),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum View {
    Atp,
    Knockout,
    Evolve,
    Finetune,
    Coevolve,
    FinetuneCoevolve,
    Match,
    Replay,
    Roster,
    Book,
    League,
    Analytics,
    Swiss,
    Nba,
}

struct TabSlot {
    running: bool,
    task_name: String,
    logs: Vec<String>,
    stop_flag: Arc<AtomicBool>,
}

impl Default for TabSlot {
    fn default() -> Self {
        Self {
            running: false,
            task_name: String::new(),
            logs: Vec::new(),
            stop_flag: Arc::new(AtomicBool::new(false)),
        }
    }
}

struct SharedState {
    tabs: HashMap<View, TabSlot>,
    thread_view: HashMap<thread::ThreadId, View>,
    events: Vec<(String, String, String)>, // (kind, title, detail)
    need_atp_refresh: bool,
    need_book_refresh: bool,
}

impl SharedState {
    fn push_log_to(&mut self, view: View, msg: String) {
        let slot = self.tabs.entry(view).or_default();
        slot.logs.push(msg);
        if slot.logs.len() > 800 {
            let d = slot.logs.len() - 800;
            slot.logs.drain(0..d);
        }
    }

    fn push_log(&mut self, msg: String) {
        let tid = thread::current().id();
        if let Some(&v) = self.thread_view.get(&tid) {
            self.push_log_to(v, msg);
        } else {
            self.push_log_to(View::Atp, msg);
        }
    }

    fn running_count(&self) -> usize {
        self.tabs.values().filter(|t| t.running).count()
    }

    fn is_tab_running(&self, v: View) -> bool {
        self.tabs.get(&v).map(|t| t.running).unwrap_or(false)
    }

    fn push_event(&mut self, kind: &str, title: String, detail: String) {
        self.events.insert(0, (kind.to_string(), title, detail));
        if self.events.len() > 80 {
            self.events.truncate(80);
        }
    }
}

#[derive(Clone)]
struct ReplayMove {
    ply: usize,
    t: usize,
    p: char,
    d: String,
    cap: Option<char>,
    esc: bool,
}

#[derive(Clone)]
struct ReplayGame {
    header: String,
    p1_set: String,
    p2_set: String,
    moves: Vec<ReplayMove>,
}

pub struct GeisterApp {
    base_dir: PathBuf,
    view: View,
    state: Arc<Mutex<SharedState>>,
    workers: usize,

    // Event panel filter
    ev_filter: String,
    atp_top_n: usize,

    // ATP data
    atp_window: usize,
    atp_all: bool,
    atp_data: Value,

    // Opening book & analytics
    book_data: Value,
    live_book_data: Value,
    analytics_data: Value,

    // Exclude chip states
    excl_ko: HashSet<String>,
    excl_lg: HashSet<String>,
    excl_sw: HashSet<String>,
    nba_reg_games: usize,
    nba_po_games: usize,
    nba_ms: u32,
    nba_repeat: usize,
    nba_promo_n: usize,
    nba_state: NbaState,

    // Task params
    ko_games: usize,
    ko_ms: u32,
    ko_repeat: usize,

    lg_games: usize,
    lg_ms: u32,
    lg_ranking_file: String,
    lg_ranking_meta: String,
    lg_ranking_rows: Vec<(usize, String, u32, u32, u32, u32, String)>, // (rank, name, pts, w, l, d, wr)

    sw_rounds: usize,
    sw_games: usize,
    sw_ms: u32,
    sw_repeat: usize,

    evo_ai: String,
    evo_gens: usize,
    evo_cands: usize,
    evo_games: usize,
    evo_ms: u32,

    ft_ai: String,
    ft_rounds: usize,
    ft_games: usize,
    ft_ms: u32,

    co_a: String,
    co_b: String,
    co_rounds: usize,
    co_cands: usize,
    co_games: usize,
    co_ms: u32,
    ftco_a: String,
    ftco_b: String,
    ftco_rounds: usize,
    ftco_games: usize,
    ftco_ms: u32,

    m_a1: String,
    m_a2: String,
    m_games: usize,
    m_ms: u32,

    // Custom local AIs
    custom_ais: Vec<CustomAi>,
    new_ai_key: String,
    new_ai_name: String,
    new_ai_bin: String,
    new_ai_mode: String,
    new_ai_msg: String,

    // Replay viewer state
    replay_files: Vec<String>,
    sel_replay_file: usize,
    replay_games: Vec<ReplayGame>,
    sel_replay_game: usize,
    replay_step: usize,
    replay_playing: bool,
    last_play_tick: Instant,
}

impl GeisterApp {
    pub fn new(cc: &eframe::CreationContext<'_>, base_dir: PathBuf) -> Self {
        setup_style_and_fonts(&cc.egui_ctx);
        let default_excl: HashSet<String> = ["v0", "v3", "v6", "v12"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let workers = thread::available_parallelism()
            .map(|n| n.get().clamp(2, 8))
            .unwrap_or(4);
        let mut app = Self {
            atp_data: Value::Null,
            book_data: Value::Null,
            live_book_data: Value::Null,
            analytics_data: Value::Null,
            state: Arc::new(Mutex::new(SharedState {
                tabs: HashMap::new(),
                thread_view: HashMap::new(),
                events: vec![(
                    "系統".into(),
                    "原生視窗就緒（支援各頁獨立背景並行）".into(),
                    format!("工作目錄：{}", base_dir.display()),
                )],
                need_atp_refresh: false,
                need_book_refresh: false,
            })),
            custom_ais: load_custom_ais(&base_dir),
            base_dir: base_dir.clone(),
            view: View::Atp,
            workers,
            ev_filter: "全部".into(),
            atp_top_n: 5,
            atp_window: 12,
            atp_all: false,
            excl_ko: default_excl.clone(),
            excl_lg: default_excl.clone(),
            nba_reg_games: 4,
            nba_po_games: 4,
            nba_ms: 50,
            nba_repeat: 1,
            nba_promo_n: 2,
            nba_state: load_nba_state(&base_dir),
            excl_sw: default_excl,
            ko_games: 20,
            ko_ms: 50,
            ko_repeat: 1,
            lg_games: 6,
            lg_ms: 40,
            lg_ranking_file: String::new(),
            lg_ranking_meta: String::new(),
            lg_ranking_rows: Vec::new(),
            sw_rounds: 5,
            sw_games: 20,
            sw_ms: 450,
            sw_repeat: 1,
            evo_ai: "v15".into(),
            evo_gens: 6,
            evo_cands: 3,
            evo_games: 20,
            evo_ms: 50,
            ft_ai: "v15".into(),
            ft_rounds: 2,
            ft_games: 16,
            ft_ms: 50,
            co_a: "v15".into(),
            co_b: "v16".into(),
            co_rounds: 6,
            co_cands: 3,
            co_games: 20,
            co_ms: 50,
            ftco_a: "v10-v4".into(),
            ftco_b: "v17".into(),
            ftco_rounds: 2,
            ftco_games: 20,
            ftco_ms: 50,
            m_a1: "v15".into(),
            m_a2: "v13".into(),
            m_games: 20,
            m_ms: 50,
            new_ai_key: String::new(),
            new_ai_name: String::new(),
            new_ai_bin: String::new(),
            new_ai_mode: "star1".into(),
            new_ai_msg: String::new(),
            replay_files: vec![],
            sel_replay_file: 0,
            replay_games: vec![],
            sel_replay_game: 0,
            replay_step: 0,
            replay_playing: false,
            last_play_tick: Instant::now(),
        };
        app.reload_atp();
        app.reload_league_ranking();
        app
    }

    fn reload_atp(&mut self) {
        let j = compute_atp_json(&self.base_dir, self.atp_window, self.atp_all);
        self.atp_data = serde_json::from_str(&j).unwrap_or(Value::Null);
    }

    fn reload_book(&mut self) {
        let p = self.base_dir.join("開局庫").join("opening_book.json");
        self.book_data = fs::read_to_string(&p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null);
        let j = compute_live_opening_book_json(&self.base_dir);
        self.live_book_data = serde_json::from_str(&j).unwrap_or(Value::Null);
    }

    fn reload_analytics(&mut self) {
        let j = compute_analytics_json(&self.base_dir);
        self.analytics_data = serde_json::from_str(&j).unwrap_or(Value::Null);
        let bj = compute_live_opening_book_json(&self.base_dir);
        self.live_book_data = serde_json::from_str(&bj).unwrap_or(Value::Null);
    }

    fn reload_replay_list(&mut self) {
        let files = list_replay_files(&self.base_dir.join("棋譜紀錄"));
        self.replay_files = files
            .iter()
            .take(60)
            .map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string())
            .collect();
        self.sel_replay_file = 0;
        self.load_selected_replay_file();
    }

    fn load_selected_replay_file(&mut self) {
        self.replay_games.clear();
        self.sel_replay_game = 0;
        self.replay_step = 0;
        self.replay_playing = false;
        let Some(fname) = self.replay_files.get(self.sel_replay_file) else {
            return;
        };
        let p = self.base_dir.join("棋譜紀錄").join(fname);
        let j = parse_games_json(&p);
        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&j) {
            for g in arr {
                let header = g["header"].as_str().unwrap_or("").to_string();
                let p1_set = g["p1Set"].as_str().unwrap_or("").to_string();
                let p2_set = g["p2Set"].as_str().unwrap_or("").to_string();
                let mut moves = Vec::new();
                if let Some(mvs) = g["moves"].as_array() {
                    for m in mvs {
                        moves.push(ReplayMove {
                            ply: m["ply"].as_u64().unwrap_or(0) as usize,
                            t: m["t"].as_u64().unwrap_or(0) as usize,
                            p: m["p"].as_str().and_then(|s| s.chars().next()).unwrap_or('A'),
                            d: m["d"].as_str().unwrap_or("NORTH").to_string(),
                            cap: m["cap"].as_str().and_then(|s| s.chars().next()),
                            esc: m["esc"].as_bool().unwrap_or(false),
                        });
                    }
                }
                self.replay_games.push(ReplayGame {
                    header,
                    p1_set,
                    p2_set,
                    moves,
                });
            }
        }
    }

    fn start_task(
        &self,
        task_name: String,
        kind: &'static str,
        f: impl FnOnce(Arc<Mutex<SharedState>>, Arc<AtomicBool>) + Send + 'static,
    ) {
        let v = self.view;
        let sf_c = {
            let mut st = self.state.lock().unwrap();
            {
                let slot = st.tabs.entry(v).or_default();
                if slot.running {
                    let msg = format!("⚠ 本頁已有任務執行中：{}", slot.task_name);
                    slot.logs.push(msg);
                    return;
                }
                slot.running = true;
                slot.task_name = task_name.clone();
                slot.logs.clear();
                slot.logs.push(format!("▶ 啟動任務：{}", task_name));
                slot.stop_flag = Arc::new(AtomicBool::new(false));
            }
            st.push_event(kind, task_name.clone(), "已開始執行（本頁獨立背景執行）...".into());
            Arc::clone(&st.tabs[&v].stop_flag)
        };
        let st_c = Arc::clone(&self.state);
        thread::spawn(move || {
            let tid = thread::current().id();
            {
                let mut st = st_c.lock().unwrap();
                st.thread_view.insert(tid, v);
            }
            f(Arc::clone(&st_c), sf_c);
            let mut st = st_c.lock().unwrap();
            st.thread_view.remove(&tid);
            if let Some(slot) = st.tabs.get_mut(&v) {
                slot.running = false;
                let done_name = slot.task_name.clone();
                slot.task_name.clear();
                slot.logs.push(format!("■ 任務結束：{}", done_name));
            }
        });
    }

    fn excl_csv(set: &HashSet<String>) -> String {
        let mut v: Vec<String> = set.iter().cloned().collect();
        v.sort();
        v.join(",")
    }

    fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
        egui::Frame::none()
            .fill(egui::Color32::from_rgb(31, 32, 36))
            .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(50, 53, 61)))
            .rounding(egui::Rounding::same(3.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                add_contents(ui)
            })
            .inner
    }

    fn draw_heading(ui: &mut egui::Ui, title: &str, sub: Option<&str>) {
        ui.label(egui::RichText::new(title).strong().size(18.0).color(egui::Color32::from_rgb(243, 244, 246)));
        if let Some(s) = sub {
            ui.label(egui::RichText::new(s).size(12.0).color(egui::Color32::from_rgb(184, 190, 201)));
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(8.0);
    }

    fn draw_excl_picker(ui: &mut egui::Ui, set: &mut HashSet<String>, atp_data: &Value, top_n: &mut usize) {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("點擊切換參賽/排除（紅色刪除線＝排除）：").small().color(egui::Color32::from_rgb(184, 190, 201)));
            if ui.small_button("預設排除").clicked() {
                set.clear();
                for k in ["v0", "v3", "v6", "v12"] {
                    set.insert(k.to_string());
                }
            }
            if ui.small_button("全部參賽").clicked() {
                set.clear();
            }
            let apply_top = ui.small_button("只留主力").clicked();
            ui.label(egui::RichText::new("保留前").small().color(egui::Color32::from_rgb(184, 190, 201)));
            ui.add(egui::DragValue::new(top_n).range(2..=25));
            ui.label(egui::RichText::new("名").small().color(egui::Color32::from_rgb(184, 190, 201)));
            if apply_top {
                let n = *top_n;
                let mut keep: Vec<String> = atp_data["rows"]
                    .as_array()
                    .map(|rows| {
                        rows.iter()
                            .filter_map(|r| r["key"].as_str())
                            .filter(|k| *k != "uct" && *k != "random")
                            .take(n)
                            .map(|s| s.to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                if keep.len() < 2 {
                    keep = ["v15", "v13", "v10", "v16", "v14(uctv2)"]
                        .iter()
                        .take(n)
                        .map(|s| s.to_string())
                        .collect();
                }
                set.clear();
                for e in ROSTER {
                    if e.key != "uct" && e.key != "random" && !keep.iter().any(|k| k == e.key) {
                        set.insert(e.key.to_string());
                    }
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for e in ROSTER {
                if e.key == "uct" || e.key == "random" {
                    continue;
                }
                let is_ex = set.contains(e.key);
                let txt = if is_ex {
                    egui::RichText::new(e.key).strikethrough().color(egui::Color32::from_rgb(246, 179, 175))
                } else {
                    egui::RichText::new(e.key).color(egui::Color32::from_rgb(215, 220, 232))
                };
                let fill = if is_ex {
                    egui::Color32::from_rgb(59, 29, 29)
                } else {
                    egui::Color32::from_rgb(38, 40, 46)
                };
                let btn = egui::Button::new(txt).fill(fill).stroke(egui::Stroke::new(
                    1.0_f32,
                    if is_ex {
                        egui::Color32::from_rgb(124, 53, 53)
                    } else {
                        egui::Color32::from_rgb(60, 64, 74)
                    },
                ));
                if ui.add(btn).clicked() {
                    if is_ex {
                        set.remove(e.key);
                    } else {
                        set.insert(e.key.to_string());
                    }
                }
            }
        });
    }

    fn draw_logbox(&self, ui: &mut egui::Ui) {
        let v = self.view;
        let (text, tab_running, tab_task, tab_sf) = {
            let st = self.state.lock().unwrap();
            if let Some(slot) = st.tabs.get(&v) {
                (
                    if slot.logs.is_empty() {
                        "本頁尚無輸出，按下上方按鈕即可獨立執行（不干擾其他分頁）。".to_string()
                    } else {
                        slot.logs.join("\n")
                    },
                    slot.running,
                    slot.task_name.clone(),
                    Some(Arc::clone(&slot.stop_flag)),
                )
            } else {
                (
                    "本頁尚無輸出，按下上方按鈕即可獨立執行（不干擾其他分頁）。".to_string(),
                    false,
                    String::new(),
                    None,
                )
            }
        };
        egui::Frame::none()
            .fill(egui::Color32::from_rgb(31, 32, 36))
            .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(50, 53, 61)))
            .rounding(egui::Rounding::same(3.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("本頁即時輸出").strong().color(egui::Color32::from_rgb(230, 231, 235)));
                    if tab_running {
                        ui.colored_label(egui::Color32::from_rgb(224, 159, 62), "●");
                        ui.label(egui::RichText::new(tab_task).small().color(egui::Color32::from_rgb(253, 186, 116)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(egui::RichText::new("⏹ 停止本頁").small().color(egui::Color32::from_rgb(246, 179, 175)))
                                        .fill(egui::Color32::from_rgb(74, 35, 35)),
                                )
                                .clicked()
                            {
                                if let Some(sf) = tab_sf {
                                    sf.store(true, Ordering::SeqCst);
                                    self.state.lock().unwrap().push_log_to(v, "⏹ 已送出本頁停止訊號...".into());
                                }
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                egui::Frame::none()
                    .fill(egui::Color32::from_rgb(18, 19, 22))
                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(50, 53, 61)))
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt(("tab_log_scroll", v as usize))
                            .stick_to_bottom(true)
                            .max_height(280.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&text)
                                            .monospace()
                                            .size(12.0)
                                            .color(egui::Color32::from_rgb(213, 216, 224)),
                                    )
                                    .wrap(),
                                );
                            });
                    });
            });
    }

    fn draw_evo_combo(ui: &mut egui::Ui, id: &str, selected: &mut String) {
        egui::ComboBox::from_id_salt(id)
            .selected_text(selected.as_str())
            .show_ui(ui, |ui| {
                for e in EVOLVABLES {
                    ui.selectable_value(selected, e.key.to_string(), e.key);
                }
            });
    }
}

impl eframe::App for GeisterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (running_cnt, cur_tab_task, need_atp, need_book, running_tabs) = {
            let mut st = self.state.lock().unwrap();
            let flag = st.need_atp_refresh;
            let bflag = st.need_book_refresh;
            st.need_atp_refresh = false;
            st.need_book_refresh = false;
            let cnt = st.running_count();
            let cur_t = st.tabs.get(&self.view).filter(|t| t.running).map(|t| t.task_name.clone()).unwrap_or_default();
            let rtabs: HashSet<View> = st.tabs.iter().filter(|(_, s)| s.running).map(|(&k, _)| k).collect();
            (cnt, cur_t, flag, bflag, rtabs)
        };
        let running = running_cnt > 0;
        if need_atp {
            self.reload_atp();
            self.reload_league_ranking();
        }
        if need_book {
            self.reload_book();
        }
        if running {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if self.replay_playing && self.last_play_tick.elapsed() >= Duration::from_millis(420) {
            self.last_play_tick = Instant::now();
            if let Some(g) = self.replay_games.get(self.sel_replay_game) {
                if self.replay_step < g.moves.len() {
                    self.replay_step += 1;
                } else {
                    self.replay_playing = false;
                }
            }
            ctx.request_repaint();
        } else if self.replay_playing {
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        // Top Bar
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::none()
                    .fill(egui::Color32::from_rgb(28, 29, 33))
                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(50, 53, 61)))
                    .inner_margin(egui::Margin::symmetric(14.0, 9.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("◆ Geister Hub").strong().size(15.0).color(egui::Color32::from_rgb(243, 244, 246)));
                    ui.add_space(10.0);
                    let dot_col = if running { egui::Color32::from_rgb(224, 159, 62) } else { egui::Color32::from_rgb(56, 161, 105) };
                    ui.colored_label(dot_col, "●");
                    let status_text = if !running {
                        "待命中（原生離線 · 各頁可獨立並行）".into()
                    } else if !cur_tab_task.is_empty() {
                        format!("執行中（共 {} 頁）：{}", running_cnt, cur_tab_task)
                    } else {
                        format!("背景執行中（共 {} 頁）", running_cnt)
                    };
                    ui.label(status_text);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let stop_btn = ui.add_enabled(
                            running,
                            egui::Button::new(egui::RichText::new("⏹ 停止全部").color(egui::Color32::from_rgb(246, 179, 175)))
                                .fill(egui::Color32::from_rgb(74, 35, 35)),
                        );
                        if stop_btn.clicked() {
                            let mut st = self.state.lock().unwrap();
                            let active_views: Vec<View> = st.tabs.iter().filter(|(_, s)| s.running).map(|(&k, _)| k).collect();
                            for av in active_views {
                                if let Some(slot) = st.tabs.get_mut(&av) {
                                    slot.stop_flag.store(true, Ordering::SeqCst);
                                    slot.logs.push("⏹ 已送出全部停止訊號...".into());
                                }
                            }
                        }
                        if ui.button("開啟棋譜夾").clicked() {
                            let _ = std::process::Command::new("open").arg(self.base_dir.join("棋譜紀錄")).spawn();
                        }
                    });
                });
            });

        // Left Sidebar Navigation
        egui::SidePanel::left("nav_panel")
            .exact_width(195.0)
            .frame(
                egui::Frame::none()
                    .fill(egui::Color32::from_rgb(31, 32, 36))
                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(50, 53, 61)))
                    .inner_margin(egui::Margin::symmetric(0.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.label(egui::RichText::new("導覽目錄").small().color(egui::Color32::from_rgb(184, 190, 201)));
                });
                ui.add_space(6.0);

                let items = [
                    (View::Atp, "1.  ATP 積分排名"),
                    (View::Knockout, "2.  隨機淘汰賽"),
                    (View::Evolve, "3.  自我進化"),
                    (View::Finetune, "4.  微調進化"),
                    (View::Coevolve, "5.  共同進化"),
                    (View::FinetuneCoevolve, "6.  微調共同進化"),
                    (View::Match, "7.  自訂單挑對戰"),
                    (View::Replay, "8.  棋譜檢視器"),
                    (View::Roster, "9.  AI 陣容一覽"),
                    (View::Book, "10. Alpha-Beta 開局庫"),
                    (View::League, "11. 巡迴循環聯賽"),
                    (View::Analytics, "12. 棋譜統計分析"),
                    (View::Swiss, "13. 瑞士制正式模擬賽"),
                    (View::Nba, "14. NBA 升降級聯賽"),
                ];
                for (v, label) in items {
                    let active = self.view == v;
                    let fill = if active { egui::Color32::from_rgb(31, 51, 82) } else { egui::Color32::TRANSPARENT };
                    let text_col = if active { egui::Color32::WHITE } else { egui::Color32::from_rgb(201, 204, 212) };
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(195.0, 32.0), egui::Sense::click());
                    let bg = if active {
                        fill
                    } else if resp.hovered() {
                        egui::Color32::from_rgb(38, 40, 46)
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, 0.0, bg);
                    if active {
                        let bar = egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height()));
                        ui.painter().rect_filled(bar, 0.0, egui::Color32::from_rgb(59, 130, 246));
                    }
                    ui.painter().text(
                        egui::pos2(rect.min.x + 14.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(13.0),
                        text_col,
                    );
                    if running_tabs.contains(&v) {
                        ui.painter().circle_filled(
                            egui::pos2(rect.max.x - 14.0, rect.center().y),
                            4.0,
                            egui::Color32::from_rgb(224, 159, 62),
                        );
                    }
                    if resp.clicked() {
                        self.view = v;
                        match v {
                            View::Atp => self.reload_atp(),
                            View::Book => self.reload_book(),
                            View::Analytics => self.reload_analytics(),
                            View::Replay if self.replay_files.is_empty() => self.reload_replay_list(),
                            _ => {}
                        }
                    }
                }
            });

        // Right Event Pool
        egui::SidePanel::right("events_panel")
            .exact_width(255.0)
            .frame(
                egui::Frame::none()
                    .fill(egui::Color32::from_rgb(31, 32, 36))
                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(50, 53, 61)))
                    .inner_margin(egui::Margin::same(10.0)),
            )
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("★ 即時戰況池").strong().size(14.0).color(egui::Color32::from_rgb(243, 244, 246)));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for k in ["全部", "淘汰賽", "進化", "對戰"] {
                        let active = self.ev_filter == k;
                        if ui.selectable_label(active, k).clicked() {
                            self.ev_filter = k.to_string();
                        }
                    }
                });
                ui.separator();
                let events = self.state.lock().unwrap().events.clone();
                egui::ScrollArea::vertical().id_salt("ev_scroll").show(ui, |ui| {
                    for (k, t, d) in events {
                        if self.ev_filter != "全部" && self.ev_filter != k {
                            continue;
                        }
                        egui::Frame::none()
                            .fill(egui::Color32::from_rgb(38, 40, 46))
                            .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(50, 53, 61)))
                            .inner_margin(egui::Margin::same(8.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(egui::RichText::new(format!("[{}]", k)).small().color(egui::Color32::from_rgb(224, 159, 62)));
                                ui.label(egui::RichText::new(t).strong().color(egui::Color32::from_rgb(243, 244, 246)));
                                ui.label(egui::RichText::new(d).small().color(egui::Color32::from_rgb(196, 201, 210)));
                            });
                        ui.add_space(6.0);
                    }
                });
            });

        // Center Workspace
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(egui::Color32::from_rgb(23, 24, 27)).inner_margin(egui::Margin::same(18.0)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("center_scroll").show(ui, |ui| match self.view {
                    View::Atp => self.render_atp(ui),
                    View::Knockout => self.render_ko(ui),
                    View::Evolve => self.render_evolve(ui),
                    View::Finetune => self.render_finetune(ui),
                    View::Coevolve => self.render_coevolve(ui),
                    View::FinetuneCoevolve => self.render_finetune_coevolve(ui),
                    View::Match => self.render_match(ui),
                    View::Replay => self.render_replay(ui),
                    View::Roster => self.render_roster(ui),
                    View::Book => self.render_book(ui),
                    View::League => self.render_league(ui),
                    View::Analytics => self.render_analytics(ui),
                    View::Swiss => self.render_swiss(ui),
                    View::Nba => self.render_nba(ui),
                });
            });
    }
}

impl GeisterApp {
    fn render_atp(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("1. ATP 滾動積分排行榜").strong().size(18.0).color(egui::Color32::from_rgb(243, 244, 246)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("歷史全部").clicked() {
                    self.atp_all = true;
                    self.reload_atp();
                }
                if ui.button("套用滾動").clicked() {
                    self.atp_all = false;
                    self.reload_atp();
                }
                ui.add(egui::DragValue::new(&mut self.atp_window).range(1..=200));
                ui.label(egui::RichText::new("視窗：").color(egui::Color32::from_rgb(184, 190, 201)));
            });
        });
        if let Some(mode) = self.atp_data["mode"].as_str() {
            ui.label(egui::RichText::new(format!("{} ｜ 已自動同步 ATP排名榜.md（含淘汰賽／聯賽／瑞士制）", mode)).small().color(egui::Color32::from_rgb(184, 190, 201)));
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(8.0);
        Self::card(ui, |ui| {
            egui::Grid::new("atp_grid").striped(true).spacing([28.0, 8.0]).min_col_width(52.0).show(ui, |ui| {
                for h in ["#", "AI", "總積分", "冠軍", "亞軍", "四強", "總戰績", "勝率"] {
                    ui.label(egui::RichText::new(h).strong().color(egui::Color32::from_rgb(196, 201, 210)));
                }
                ui.end_row();
                if let Some(rows) = self.atp_data["rows"].as_array() {
                    for (i, r) in rows.iter().enumerate() {
                        ui.label(egui::RichText::new((i + 1).to_string()).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(r["key"].as_str().unwrap_or("")).strong().color(egui::Color32::from_rgb(255, 255, 255)));
                        ui.label(egui::RichText::new(r["pts"].as_u64().unwrap_or(0).to_string()).strong().color(egui::Color32::from_rgb(224, 159, 62)));
                        ui.label(egui::RichText::new(r["titles"].as_u64().unwrap_or(0).to_string()).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(r["finals"].as_u64().unwrap_or(0).to_string()).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(r["sfs"].as_u64().unwrap_or(0).to_string()).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(format!("{}-{}-{}", r["w"].as_u64().unwrap_or(0), r["l"].as_u64().unwrap_or(0), r["d"].as_u64().unwrap_or(0))).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(format!("{:.1}%", r["wr"].as_f64().unwrap_or(0.0))).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.end_row();
                    }
                }
            });
        });

        ui.add_space(14.0);
        ui.columns(2, |cols| {
            // Left: Equal-window Swiss Breakdown
            Self::card(&mut cols[0], |ui| {
                let sw_cnt = self.atp_data["sw_count"].as_u64().unwrap_or(0);
                ui.label(egui::RichText::new(format!("瑞士輪積分細分（近 {} 場）", sw_cnt)).strong().size(14.0).color(egui::Color32::from_rgb(147, 197, 253)));
                ui.add_space(6.0);
                let sw_rows = self.atp_data["sw_rows"].as_array();
                if sw_rows.map(|a| a.is_empty()).unwrap_or(true) {
                    ui.label(egui::RichText::new("（無瑞士輪紀錄）").small().color(egui::Color32::from_rgb(156, 163, 175)));
                } else {
                    egui::Grid::new("atp_sw_grid").striped(true).spacing([18.0, 6.0]).min_col_width(36.0).show(ui, |ui| {
                        for h in ["#", "AI", "瑞士積分", "戰績", "勝率"] {
                            ui.label(egui::RichText::new(h).small().strong().color(egui::Color32::from_rgb(196, 201, 210)));
                        }
                        ui.end_row();
                        for (i, r) in sw_rows.unwrap().iter().enumerate() {
                            ui.label(egui::RichText::new((i + 1).to_string()).color(egui::Color32::from_rgb(209, 213, 219)));
                            ui.label(egui::RichText::new(r["key"].as_str().unwrap_or("")).strong().color(egui::Color32::WHITE));
                            ui.label(egui::RichText::new(r["pts"].as_u64().unwrap_or(0).to_string()).strong().color(egui::Color32::from_rgb(96, 165, 250)));
                            ui.label(egui::RichText::new(format!("{}-{}-{}", r["w"].as_u64().unwrap_or(0), r["l"].as_u64().unwrap_or(0), r["d"].as_u64().unwrap_or(0))).small().color(egui::Color32::from_rgb(209, 213, 219)));
                            ui.label(egui::RichText::new(format!("{:.1}%", r["wr"].as_f64().unwrap_or(0.0))).small().color(egui::Color32::from_rgb(184, 190, 201)));
                            ui.end_row();
                        }
                    });
                }
            });

            // Right: Equal-window Random Knockout Breakdown
            Self::card(&mut cols[1], |ui| {
                let ko_cnt = self.atp_data["ko_count"].as_u64().unwrap_or(0);
                ui.label(egui::RichText::new(format!("隨機淘汰賽積分細分（近 {} 場）", ko_cnt)).strong().size(14.0).color(egui::Color32::from_rgb(253, 186, 116)));
                ui.add_space(6.0);
                let ko_rows = self.atp_data["ko_rows"].as_array();
                if ko_rows.map(|a| a.is_empty()).unwrap_or(true) {
                    ui.label(egui::RichText::new("（無淘汰賽紀錄）").small().color(egui::Color32::from_rgb(156, 163, 175)));
                } else {
                    egui::Grid::new("atp_ko_grid").striped(true).spacing([18.0, 6.0]).min_col_width(36.0).show(ui, |ui| {
                        for h in ["#", "AI", "淘汰積分", "冠/亞/四", "勝率"] {
                            ui.label(egui::RichText::new(h).small().strong().color(egui::Color32::from_rgb(196, 201, 210)));
                        }
                        ui.end_row();
                        for (i, r) in ko_rows.unwrap().iter().enumerate() {
                            ui.label(egui::RichText::new((i + 1).to_string()).color(egui::Color32::from_rgb(209, 213, 219)));
                            ui.label(egui::RichText::new(r["key"].as_str().unwrap_or("")).strong().color(egui::Color32::WHITE));
                            ui.label(egui::RichText::new(r["pts"].as_u64().unwrap_or(0).to_string()).strong().color(egui::Color32::from_rgb(251, 146, 60)));
                            ui.label(egui::RichText::new(format!("{}/{}/{}", r["titles"].as_u64().unwrap_or(0), r["finals"].as_u64().unwrap_or(0), r["sfs"].as_u64().unwrap_or(0))).small().color(egui::Color32::from_rgb(209, 213, 219)));
                            ui.label(egui::RichText::new(format!("{:.1}%", r["wr"].as_f64().unwrap_or(0.0))).small().color(egui::Color32::from_rgb(184, 190, 201)));
                            ui.end_row();
                        }
                    });
                }
            });
        });
    }

    fn render_ko(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(ui, "2. 隨機抽籤淘汰賽", Some("完賽後自動寫入棋譜並結算 ATP 積分"));
        Self::card(ui, |ui| {
            Self::draw_excl_picker(ui, &mut self.excl_ko, &self.atp_data, &mut self.atp_top_n);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label("每場局數:");
                ui.add(egui::DragValue::new(&mut self.ko_games).range(2..=200));
                ui.label("時間(ms):");
                ui.add(egui::DragValue::new(&mut self.ko_ms).range(5..=5000));
                ui.label("連跑屆數:");
                ui.add(egui::DragValue::new(&mut self.ko_repeat).range(1..=50));
                if ui.add(egui::Button::new(egui::RichText::new("▶ 開始淘汰賽").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                    let bd = self.base_dir.clone();
                    let excl = Self::excl_csv(&self.excl_ko);
                    let (games, ms, workers, repeat) = (self.ko_games, self.ko_ms, self.workers, self.ko_repeat.max(1));
                    let title = if repeat > 1 {
                        format!("隨機淘汰賽 × {} 屆（{} 局, {}ms）", repeat, games, ms)
                    } else {
                        format!("隨機淘汰賽（{} 局, {}ms）", games, ms)
                    };
                    self.start_task(title, "淘汰賽", move |st, sf| {
                        for idx in 1..=repeat {
                            if sf.load(Ordering::SeqCst) { break; }
                            if repeat > 1 {
                                let mut s = st.lock().unwrap();
                                s.push_log(format!("\n========== 第 {}/{} 屆隨機淘汰賽 ==========", idx, repeat));
                            }
                            let st_l = Arc::clone(&st);
                            let mut cb = |line: String| {
                                let mut s = st_l.lock().unwrap();
                                if line.contains("總冠軍") {
                                    let tag = if repeat > 1 {
                                        format!("第 {}/{} 屆冠軍出爐", idx, repeat)
                                    } else {
                                        "淘汰賽冠軍出爐".into()
                                    };
                                    s.push_event("淘汰賽", tag, line.trim().to_string());
                                }
                                s.push_log(line);
                            };
                            run_knockout_cb(&bd, &excl, games, ms, workers, false, false, &sf, &mut cb);
                            if !sf.load(Ordering::SeqCst) {
                                let _ = compute_atp_json(&bd, 12, false);
                                let _ = compute_live_opening_book_json(&bd);
                                let mut s = st.lock().unwrap();
                                s.need_atp_refresh = true;
                                s.need_book_refresh = true;
                                s.push_log("✓ ATP 滾動積分與動態開局庫已自動更新".into());
                            }
                        }
                        if repeat > 1 && !sf.load(Ordering::SeqCst) {
                            let mut s = st.lock().unwrap();
                            s.push_log(format!("\n✓ 全部 {} 屆隨機淘汰賽皆已完成！", repeat));
                        }
                    });
                }
            });
        });
        ui.add_space(10.0);
        self.draw_logbox(ui);
    }

    fn render_evolve(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(ui, "3. 自我進化 (Self-Evolution)", Some("突變候選挑戰現任冠軍，勝出自動寫回 JSON 並重編譯"));
        Self::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("目標 AI:");
                Self::draw_evo_combo(ui, "evo_ai_cb", &mut self.evo_ai);
                ui.label("代數:");
                ui.add(egui::DragValue::new(&mut self.evo_gens).range(1..=100));
                ui.label("候選:");
                ui.add(egui::DragValue::new(&mut self.evo_cands).range(1..=20));
                ui.label("局數:");
                ui.add(egui::DragValue::new(&mut self.evo_games).range(2..=200));
                ui.label("時間(ms):");
                ui.add(egui::DragValue::new(&mut self.evo_ms).range(5..=5000));
                if ui.add(egui::Button::new(egui::RichText::new("▶ 啟動自我進化").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                    let bd = self.base_dir.clone();
                    let key = self.evo_ai.clone();
                    let (gens, cands, games, ms, workers) = (self.evo_gens, self.evo_cands, self.evo_games, self.evo_ms, self.workers);
                    self.start_task(format!("自我進化 {}（{} 代）", key, gens), "進化", move |st, sf| {
                        let Some(spec) = find_evolvable(&key) else { return; };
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
                }
            });
        });
        ui.add_space(10.0);
        self.draw_logbox(ui);
    }

    fn render_finetune(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(ui, "4. 微調進化 (Coordinate Ascent)", Some("逐一微調單一參數 ±步幅，複驗通過才晉升"));
        Self::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("目標 AI:");
                Self::draw_evo_combo(ui, "ft_ai_cb", &mut self.ft_ai);
                ui.label("輪數:");
                ui.add(egui::DragValue::new(&mut self.ft_rounds).range(1..=20));
                ui.label("局數:");
                ui.add(egui::DragValue::new(&mut self.ft_games).range(2..=200));
                ui.label("時間(ms):");
                ui.add(egui::DragValue::new(&mut self.ft_ms).range(5..=5000));
                if ui.add(egui::Button::new(egui::RichText::new("▶ 啟動微調進化").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                    let bd = self.base_dir.clone();
                    let key = self.ft_ai.clone();
                    let (rounds, games, ms, workers) = (self.ft_rounds, self.ft_games, self.ft_ms, self.workers);
                    self.start_task(format!("微調進化 {}（{} 輪）", key, rounds), "進化", move |st, sf| {
                        let Some(spec) = find_evolvable(&key) else { return; };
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
                }
            });
        });
        ui.add_space(10.0);
        self.draw_logbox(ui);
    }

    fn render_coevolve(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(ui, "5. 共同進化 (Co-Evolution)", Some("兩支 AI 輪流突變互打，通過自檢才升級"));
        Self::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("AI A:");
                Self::draw_evo_combo(ui, "co_a_cb", &mut self.co_a);
                ui.label("AI B:");
                Self::draw_evo_combo(ui, "co_b_cb", &mut self.co_b);
                ui.label("輪數:");
                ui.add(egui::DragValue::new(&mut self.co_rounds).range(1..=50));
                ui.label("候選:");
                ui.add(egui::DragValue::new(&mut self.co_cands).range(1..=20));
                ui.label("局數:");
                ui.add(egui::DragValue::new(&mut self.co_games).range(2..=200));
                ui.label("時間(ms):");
                ui.add(egui::DragValue::new(&mut self.co_ms).range(5..=5000));
                if ui.add(egui::Button::new(egui::RichText::new("▶ 啟動共同進化").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                    let bd = self.base_dir.clone();
                    let (ka, kb) = (self.co_a.clone(), self.co_b.clone());
                    let (rounds, cands, games, ms, workers) = (self.co_rounds, self.co_cands, self.co_games, self.co_ms, self.workers);
                    self.start_task(format!("共同進化 {} ↔ {}", ka, kb), "進化", move |st, sf| {
                        let (Some(sa), Some(sb)) = (find_evolvable(&ka), find_evolvable(&kb)) else { return; };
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
                }
            });
        });
        ui.add_space(10.0);
        self.draw_logbox(ui);
    }

    fn render_finetune_coevolve(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(ui, "6. 微調共同進化 (Fine-Tune Co-Evo)", Some("兩支 AI 輪流單參數 ±步幅微調對戰對手，自檢通過才升級"));
        Self::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("AI A:");
                Self::draw_evo_combo(ui, "ftco_a_cb", &mut self.ftco_a);
                ui.label("AI B:");
                Self::draw_evo_combo(ui, "ftco_b_cb", &mut self.ftco_b);
                ui.label("輪數:");
                ui.add(egui::DragValue::new(&mut self.ftco_rounds).range(1..=20));
                ui.label("局數:");
                ui.add(egui::DragValue::new(&mut self.ftco_games).range(2..=200));
                ui.label("時間(ms):");
                ui.add(egui::DragValue::new(&mut self.ftco_ms).range(5..=5000));
                if ui.add(egui::Button::new(egui::RichText::new("▶ 啟動微調共同進化").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                    let bd = self.base_dir.clone();
                    let (ka, kb) = (self.ftco_a.clone(), self.ftco_b.clone());
                    let (rounds, games, ms, workers) = (self.ftco_rounds, self.ftco_games, self.ftco_ms, self.workers);
                    self.start_task(format!("微調共同進化 {} ↔ {}", ka, kb), "進化", move |st, sf| {
                        let (Some(sa), Some(sb)) = (find_evolvable(&ka), find_evolvable(&kb)) else { return; };
                        let st_l = Arc::clone(&st);
                        let mut cb = |line: String| {
                            let mut s = st_l.lock().unwrap();
                            if line.contains("[UP]") || line.contains("完成") {
                                s.push_event("進化", format!("{}↔{} 微調共進", sa.key, sb.key), line.trim().to_string());
                            }
                            s.push_log(line);
                        };
                        run_finetune_co_evolution_cb(&bd, sa, sb, rounds, games, ms, workers, &sf, &mut cb);
                    });
                }
            });
        });
        ui.add_space(10.0);
        self.draw_logbox(ui);
    }

    fn render_match(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(ui, "7. 自訂單挑對戰", Some("任意兩支 AI 交換先後手對戰（不計入 ATP 積分）"));
        Self::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
            ui.label("AI 1:");
            egui::ComboBox::from_id_salt("m_a1").selected_text(&self.m_a1).show_ui(ui, |ui| {
                for e in ROSTER {
                    ui.selectable_value(&mut self.m_a1, e.key.to_string(), format!("{} — {}", e.key, e.name));
                }
                for c in &self.custom_ais {
                    ui.selectable_value(&mut self.m_a1, c.key.clone(), format!("{} — {} [本地]", c.key, c.name));
                }
            });
            ui.label("AI 2:");
            egui::ComboBox::from_id_salt("m_a2").selected_text(&self.m_a2).show_ui(ui, |ui| {
                for e in ROSTER {
                    ui.selectable_value(&mut self.m_a2, e.key.to_string(), format!("{} — {}", e.key, e.name));
                }
                for c in &self.custom_ais {
                    ui.selectable_value(&mut self.m_a2, c.key.clone(), format!("{} — {} [本地]", c.key, c.name));
                }
            });
            ui.label("局數:");
            ui.add(egui::DragValue::new(&mut self.m_games).range(1..=500));
            ui.label("時間(ms):");
            ui.add(egui::DragValue::new(&mut self.m_ms).range(5..=5000));
            if ui.add(egui::Button::new(egui::RichText::new("▶ 開打").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                let bd = self.base_dir.clone();
                let (a1, a2, games, ms, workers) = (self.m_a1.clone(), self.m_a2.clone(), self.m_games, self.m_ms, self.workers);
                let customs = self.custom_ais.clone();
                self.start_task(format!("單挑 {} vs {}（{} 局）", a1, a2, games), "對戰", move |st, _sf| {
                    let resolve = |k: &str| -> Option<(String, String, AiCmd)> {
                        if let Some((_, e)) = find_ai(k) {
                            return Some((e.key.to_string(), e.name.to_string(), AiCmd::from_entry(&bd, e, ms, None, None)));
                        }
                        if let Some(c) = customs.iter().find(|c| c.key == k) {
                            return Some((c.key.clone(), c.name.clone(), c.to_cmd(&bd, ms)));
                        }
                        None
                    };
                    let (Some((k1, n1, cmd1)), Some((k2, n2, cmd2))) = (resolve(&a1), resolve(&a2)) else {
                        st.lock().unwrap().push_log("找不到指定的 AI".into());
                        return;
                    };
                    let t0 = Instant::now();
                    let outcomes = play_series(&cmd1, &cmd2, games, workers, true);
                    let (w1, w2, d) = count_wld(&outcomes);
                    let wr1 = if w1 + w2 > 0 { w1 as f64 / (w1 + w2) as f64 * 100.0 } else { 50.0 };
                    let mut all_replays = vec![format!("=== Geister 對戰棋譜：{} vs {} ({} 場, {}ms/步) ===\n", n1, n2, games, ms)];
                    for (gi, o) in outcomes.iter().enumerate() {
                        let g = gi + 1;
                        let swap = g % 2 == 0;
                        let p1_l = if swap { &n2 } else { &n1 };
                        let p2_l = if swap { &n1 } else { &n2 };
                        let wl = match o.winner { 0 => "和局", 1 => n1.as_str(), _ => n2.as_str() };
                        all_replays.push(format!("\n--- Game {}/{} | P1={} vs P2={} | Winner={} ({}, {}步) ---", g, games, p1_l, p2_l, wl, o.reason, o.plies));
                        all_replays.extend(o.record.iter().cloned());
                    }
                    let rpath = bd.join("棋譜紀錄").join(format!("match_{}.txt", timestamp_tag()));
                    let _ = fs::create_dir_all(bd.join("棋譜紀錄"));
                    let _ = fs::write(&rpath, all_replays.join("\n") + "\n");
                    let summary = format!("{} {}W - {} {}W - {}D (勝率 {:.1}%, 耗時 {:.1}s)", k1, w1, k2, w2, d, wr1, t0.elapsed().as_secs_f64());
                    let mut s = st.lock().unwrap();
                    s.push_log(summary.clone());
                    s.push_event("對戰", format!("{} vs {}", k1, k2), summary);
                    let _ = compute_live_opening_book_json(&bd);
                    s.need_book_refresh = true;
                });
            }
            });
        });
        ui.add_space(10.0);
        self.draw_logbox(ui);
    }

    fn render_replay(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("8. 視覺化棋譜檢視器");
            if ui.button("↻ 重整").clicked() {
                self.reload_replay_list();
            }
        });
        ui.label(egui::RichText::new("藍鬼＝藍圈、紅鬼＝紅圈、P2（上方）＝甲乙丙丁戊己庚辛").small().color(egui::Color32::from_rgb(184, 190, 201)));
        ui.separator();

        let prev_f = self.sel_replay_file;
        let prev_g = self.sel_replay_game;
        ui.horizontal_wrapped(|ui| {
            ui.label("棋譜檔:");
            let cur_f = self.replay_files.get(self.sel_replay_file).map(|s| s.as_str()).unwrap_or("(無)");
            egui::ComboBox::from_id_salt("rep_file_cb").width(280.0).selected_text(cur_f).show_ui(ui, |ui| {
                for (i, f) in self.replay_files.iter().enumerate() {
                    ui.selectable_value(&mut self.sel_replay_file, i, f);
                }
            });
            ui.label("局數:");
            let cur_g = self.replay_games.get(self.sel_replay_game).map(|g| format!("#{} ({}步)", self.sel_replay_game + 1, g.moves.len())).unwrap_or_else(|| "(無)".into());
            egui::ComboBox::from_id_salt("rep_game_cb").width(150.0).selected_text(cur_g).show_ui(ui, |ui| {
                for (i, g) in self.replay_games.iter().enumerate() {
                    ui.selectable_value(&mut self.sel_replay_game, i, format!("#{} ({}步)", i + 1, g.moves.len()));
                }
            });
        });
        if self.sel_replay_file != prev_f {
            self.load_selected_replay_file();
        } else if self.sel_replay_game != prev_g {
            self.replay_step = 0;
            self.replay_playing = false;
        }

        let Some(game) = self.replay_games.get(self.sel_replay_game).cloned() else {
            ui.label("尚未載入棋譜。");
            return;
        };

        // Simulate board at self.replay_step
        let mut pls = [[(0i32, 0i32, 'B', false, false); 8]; 2];
        for (pi, reds) in [game.p1_set.as_str(), game.p2_set.as_str()].iter().enumerate() {
            for i in 0..8 {
                let ch = (b'A' + i as u8) as char;
                pls[pi][i] = (INIT_POS[i].0, INIT_POS[i].1, if reds.contains(ch) { 'R' } else { 'B' }, true, false);
            }
        }
        let mut desc = "初始佈陣".to_string();
        for mv in game.moves.iter().take(self.replay_step) {
            let pi = (mv.p as u8).wrapping_sub(b'A') as usize;
            if pi >= 8 { continue; }
            let lbl = if mv.t == 1 { P2_LABELS[pi].to_string() } else { mv.p.to_string() };
            let (dx, dy) = match mv.d.as_str() {
                "NORTH" | "N" => (0, -1),
                "SOUTH" | "S" => (0, 1),
                "WEST" | "W" => (-1, 0),
                "EAST" | "E" => (1, 0),
                _ => continue,
            };
            if mv.esc {
                pls[mv.t][pi].4 = true;
                desc = format!("Ply {}: P{} {},{} → 逃脫獲勝！", mv.ply, mv.t + 1, lbl, mv.d);
                break;
            }
            let nx = pls[mv.t][pi].0 + dx;
            let ny = pls[mv.t][pi].1 + dy;
            pls[mv.t][pi].0 = nx;
            pls[mv.t][pi].1 = ny;
            for op in &mut pls[1 - mv.t] {
                if op.3 && op.0 == 5 - nx && op.1 == 5 - ny {
                    op.3 = false;
                    break;
                }
            }
            desc = format!("Ply {}: P{} {},{}{}", mv.ply, mv.t + 1, lbl, mv.d, match mv.cap {
                Some(c) => format!(" (吃掉 {})", c),
                None => String::new(),
            });
        }

        ui.add_space(10.0);
        ui.horizontal_top(|ui| {
            // 6x6 Visual Board
            ui.vertical(|ui| {
                let p2_set_lbl: String = game.p2_set.chars().filter_map(|c| {
                    let idx = (c as u8).wrapping_sub(b'A') as usize;
                    P2_LABELS.get(idx).copied()
                }).collect();
                ui.label(egui::RichText::new(format!("P2 紅: {}", p2_set_lbl)).small().color(egui::Color32::GRAY));
                let cell = 48.0;
                let (rect, _) = ui.allocate_exact_size(egui::vec2(cell * 6.0, cell * 6.0), egui::Sense::hover());
                let painter = ui.painter_at(rect);
                for y in 0..6 {
                    for x in 0..6 {
                        let crect = egui::Rect::from_min_size(
                            rect.min + egui::vec2(x as f32 * cell, y as f32 * cell),
                            egui::vec2(cell - 1.0, cell - 1.0),
                        );
                        let bg = if y == 0 && (x == 0 || x == 5) {
                            egui::Color32::from_rgb(29, 40, 56)
                        } else if y == 5 && (x == 0 || x == 5) {
                            egui::Color32::from_rgb(44, 33, 36)
                        } else {
                            egui::Color32::from_rgb(28, 30, 36)
                        };
                        painter.rect_filled(crect, 0.0, bg);
                    }
                }
                for (pi, side) in pls.iter().enumerate() {
                    for (i, &(x, y, col, alive, esc)) in side.iter().enumerate() {
                        if !alive || esc { continue; }
                        let (gx, gy) = if pi == 0 { (x, y) } else { (5 - x, 5 - y) };
                        let center = rect.min + egui::vec2((gx as f32 + 0.5) * cell, (gy as f32 + 0.5) * cell);
                        let fill = if col == 'B' {
                            egui::Color32::from_rgb(37, 99, 235)
                        } else {
                            egui::Color32::from_rgb(220, 38, 38)
                        };
                        let stroke_col = if col == 'B' {
                            egui::Color32::from_rgb(147, 197, 253)
                        } else {
                            egui::Color32::from_rgb(252, 165, 165)
                        };
                        // Directional triangle: P1 points UP (▲), P2 points DOWN (▼)
                        let r = 20.0_f32;
                        let (pts, text_y_off) = if pi == 0 {
                            (
                                vec![
                                    egui::pos2(center.x, center.y - r),
                                    egui::pos2(center.x - r * 0.92, center.y + r * 0.78),
                                    egui::pos2(center.x + r * 0.92, center.y + r * 0.78),
                                ],
                                4.5_f32,
                            )
                        } else {
                            (
                                vec![
                                    egui::pos2(center.x, center.y + r),
                                    egui::pos2(center.x - r * 0.92, center.y - r * 0.78),
                                    egui::pos2(center.x + r * 0.92, center.y - r * 0.78),
                                ],
                                -4.5_f32,
                            )
                        };
                        painter.add(egui::Shape::convex_polygon(
                            pts,
                            fill,
                            egui::Stroke::new(2.0_f32, stroke_col),
                        ));
                        let lbl = if pi == 0 {
                            ((b'A' + i as u8) as char).to_string()
                        } else {
                            P2_LABELS[i].to_string()
                        };
                        painter.text(
                            egui::pos2(center.x, center.y + text_y_off),
                            egui::Align2::CENTER_CENTER,
                            lbl,
                            egui::FontId::proportional(13.0),
                            egui::Color32::WHITE,
                        );
                    }
                }
                ui.label(egui::RichText::new(format!("P1 紅: {}", game.p1_set)).small().color(egui::Color32::GRAY));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("|◀").clicked() { self.replay_step = 0; self.replay_playing = false; }
                    if ui.button("◀").clicked() { self.replay_step = self.replay_step.saturating_sub(1); self.replay_playing = false; }
                    if ui.button(if self.replay_playing { "暫停" } else { "播放" }).clicked() {
                        self.replay_playing = !self.replay_playing;
                        self.last_play_tick = Instant::now();
                    }
                    if ui.button("▶").clicked() && self.replay_step < game.moves.len() { self.replay_step += 1; }
                    if ui.button("▶|").clicked() { self.replay_step = game.moves.len(); self.replay_playing = false; }
                });
                ui.add(egui::Slider::new(&mut self.replay_step, 0..=game.moves.len()).text("步數"));
                ui.label(egui::RichText::new(format!("[{}/{}] {}", self.replay_step, game.moves.len(), desc)).small());
            });

            ui.add_space(14.0);
            // Move List
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(&game.header).strong().color(egui::Color32::from_rgb(224, 159, 62)));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().id_salt("moves_scroll").max_height(390.0).show(ui, |ui| {
                    for (i, m) in game.moves.iter().enumerate() {
                        let pi = (m.p as u8).wrapping_sub(b'A') as usize;
                        let lbl = if m.t == 1 && pi < 8 { P2_LABELS[pi].to_string() } else { m.p.to_string() };
                        let extra = if m.esc { " ⚑逃脫".into() } else if let Some(c) = m.cap { format!(" ✕吃{}", c) } else { String::new() };
                        let line = format!("Ply {:>3}: P{} {},{}{}", m.ply, m.t + 1, lbl, m.d, extra);
                        if ui.selectable_label(self.replay_step == i + 1, egui::RichText::new(line).monospace().size(12.0)).clicked() {
                            self.replay_step = i + 1;
                            self.replay_playing = false;
                        }
                    }
                });
            });
        });
    }

    fn render_roster(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(ui, "9. AI 陣容一覽", Some("內建 AI 偵測＋自行新增本地 AI（自動儲存至 custom_ais.json，免重編譯）"));

        Self::card(ui, |ui| {
            ui.label(egui::RichText::new("＋ 新增本地 AI").strong().color(egui::Color32::from_rgb(255, 255, 255)));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("代號:");
                ui.add(egui::TextEdit::singleline(&mut self.new_ai_key).hint_text("如 v17").desired_width(75.0));
                ui.label("名稱:");
                ui.add(egui::TextEdit::singleline(&mut self.new_ai_name).hint_text("顯示名稱").desired_width(130.0));
                ui.label("執行檔路徑:");
                ui.add(egui::TextEdit::singleline(&mut self.new_ai_bin).hint_text("相對 hw2/ 或完整路徑").desired_width(210.0));
                if ui.button("選擇檔案...").clicked() {
                    let out = std::process::Command::new("osascript")
                        .args([
                            "-e",
                            "POSIX path of (choose file with prompt \"選擇 Geister AI 執行檔\")",
                        ])
                        .output();
                    if let Ok(o) = out {
                        if o.status.success() {
                            let picked = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            if !picked.is_empty() {
                                if self.new_ai_key.trim().is_empty() {
                                    if let Some(stem) = Path::new(&picked).file_stem().and_then(|s| s.to_str()) {
                                        self.new_ai_key = stem.to_string();
                                        if self.new_ai_name.trim().is_empty() {
                                            self.new_ai_name = stem.to_string();
                                        }
                                    }
                                }
                                self.new_ai_bin = picked;
                                self.new_ai_msg = "已選取檔案，確認模式後點「加入 AI」".into();
                            }
                        }
                    }
                }
                ui.label("模式:");
                egui::ComboBox::from_id_salt("new_ai_mode").selected_text(if self.new_ai_mode.is_empty() { "UCT" } else { &self.new_ai_mode }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.new_ai_mode, "star1".into(), "star1");
                    ui.selectable_value(&mut self.new_ai_mode, "star2".into(), "star2");
                    ui.selectable_value(&mut self.new_ai_mode, "star0".into(), "star0");
                    ui.selectable_value(&mut self.new_ai_mode, "".into(), "UCT (無參數)");
                });
                if ui.add(egui::Button::new(egui::RichText::new("加入 AI").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                    let key = self.new_ai_key.trim().to_string();
                    let bin = self.new_ai_bin.trim().trim_matches('"').trim_matches('\'').to_string();
                    if key.is_empty() || bin.is_empty() {
                        self.new_ai_msg = "請填寫「代號」與「執行檔路徑」".into();
                    } else if ROSTER.iter().any(|e| e.key == key) || self.custom_ais.iter().any(|c| c.key == key) {
                        self.new_ai_msg = format!("代號「{}」已存在", key);
                    } else {
                        let name = if self.new_ai_name.trim().is_empty() { key.clone() } else { self.new_ai_name.trim().to_string() };
                        let entry = CustomAi { key: key.clone(), name, bin, mode: self.new_ai_mode.clone() };
                        let ok = entry.exists(&self.base_dir);
                        self.custom_ais.push(entry);
                        let _ = save_custom_ais(&self.base_dir, &self.custom_ais);
                        self.new_ai_msg = if ok {
                            format!("✓ 已加入「{}」（檔案就緒，可至單挑對戰使用）", key)
                        } else {
                            format!("⚠ 已加入「{}」，但找不到該路徑檔案", key)
                        };
                        self.new_ai_key.clear();
                        self.new_ai_name.clear();
                        self.new_ai_bin.clear();
                    }
                }
            });
            if !self.new_ai_msg.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(&self.new_ai_msg).small().color(egui::Color32::from_rgb(224, 159, 62)));
            }
        });
        ui.add_space(10.0);

        if !self.custom_ais.is_empty() {
            let mut remove_idx: Option<usize> = None;
            Self::card(ui, |ui| {
                ui.label(egui::RichText::new("自訂本地 AI").strong().color(egui::Color32::from_rgb(255, 255, 255)));
                ui.add_space(4.0);
                egui::Grid::new("custom_roster_grid").striped(true).spacing([20.0, 6.0]).show(ui, |ui| {
                    for h in ["代號", "名稱", "模式", "狀態", "操作"] {
                        ui.label(egui::RichText::new(h).strong().color(egui::Color32::from_rgb(196, 201, 210)));
                    }
                    ui.end_row();
                    for (i, c) in self.custom_ais.iter().enumerate() {
                        let ok = c.exists(&self.base_dir);
                        ui.label(egui::RichText::new(&c.key).strong().color(egui::Color32::from_rgb(255, 255, 255)));
                        ui.label(egui::RichText::new(&c.name).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(if c.mode.is_empty() { "UCT" } else { &c.mode }).color(egui::Color32::from_rgb(200, 205, 215)));
                        ui.colored_label(
                            if ok { egui::Color32::from_rgb(126, 224, 163) } else { egui::Color32::from_rgb(246, 179, 175) },
                            if ok { "已就緒" } else { "缺檔" },
                        );
                        if ui.small_button("移除").clicked() {
                            remove_idx = Some(i);
                        }
                        ui.end_row();
                    }
                });
            });
            if let Some(i) = remove_idx {
                self.custom_ais.remove(i);
                let _ = save_custom_ais(&self.base_dir, &self.custom_ais);
            }
            ui.add_space(10.0);
        }

        Self::card(ui, |ui| {
            egui::Grid::new("roster_grid").striped(true).spacing([22.0, 8.0]).show(ui, |ui| {
                for h in ["代號", "名稱", "模式", "狀態"] {
                    ui.label(egui::RichText::new(h).strong().color(egui::Color32::from_rgb(196, 201, 210)));
                }
                ui.end_row();
                for e in ROSTER {
                    let ok = self.base_dir.join(e.rel_bin).exists();
                    ui.label(egui::RichText::new(e.key).strong().color(egui::Color32::from_rgb(255, 255, 255)));
                    ui.label(egui::RichText::new(e.name).color(egui::Color32::from_rgb(230, 231, 235)));
                    ui.label(egui::RichText::new(if e.mode.is_empty() { "UCT" } else { e.mode }).color(egui::Color32::from_rgb(200, 205, 215)));
                    ui.colored_label(
                        if ok { egui::Color32::from_rgb(126, 224, 163) } else { egui::Color32::from_rgb(246, 179, 175) },
                        if ok { "已就緒" } else { "缺檔" },
                    );
                    ui.end_row();
                }
            });
        });
    }

    fn render_book(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("10. Alpha-Beta 開局庫").strong().size(18.0).color(egui::Color32::from_rgb(243, 244, 246)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("↻ 重新載入").clicked() {
                    self.reload_book();
                }
            });
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(8.0);
        if self.book_data.is_null() {
            ui.label("尚未找到 開局庫/opening_book.json");
            return;
        }
        Self::card(ui, |ui| {
            egui::Grid::new("book_grid").striped(true).spacing([24.0, 8.0]).show(ui, |ui| {
                for h in ["#", "佈陣", "第 1 步", "戰績", "勝率", "平均步數"] {
                    ui.label(egui::RichText::new(h).strong().color(egui::Color32::from_rgb(196, 201, 210)));
                }
                ui.end_row();
                if let Some(arr) = self.book_data["top_entries"].as_array() {
                    for (i, r) in arr.iter().enumerate() {
                        ui.label(egui::RichText::new((i + 1).to_string()).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(r["setup"].as_str().unwrap_or("")).strong().color(egui::Color32::from_rgb(255, 255, 255)));
                        ui.label(egui::RichText::new(r["ply1_move"].as_str().unwrap_or("")).monospace().color(egui::Color32::from_rgb(147, 197, 253)));
                        ui.label(egui::RichText::new(format!("{}-{}-{}", r["w"].as_u64().unwrap_or(0), r["l"].as_u64().unwrap_or(0), r["d"].as_u64().unwrap_or(0))).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(format!("{:.1}%", r["win_rate"].as_f64().unwrap_or(0.0))).strong().color(egui::Color32::from_rgb(224, 159, 62)));
                        ui.label(egui::RichText::new(format!("{:.1}", r["avg_plies"].as_f64().unwrap_or(0.0))).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.end_row();
                    }
                }
            });
        });

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("動態開局庫（隨比賽自動更新）").strong().size(16.0).color(egui::Color32::from_rgb(243, 244, 246)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("↻ 立即重算").clicked() {
                    self.reload_book();
                }
            });
        });
        let l_files = self.live_book_data["files"].as_u64().unwrap_or(0);
        let l_games = self.live_book_data["total_games"].as_u64().unwrap_or(0);
        let l_time = self.live_book_data["updated_at"].as_str().unwrap_or("—");
        ui.label(egui::RichText::new(format!("掃描 {} 份棋譜 ｜ 共 {} 局 ｜ 更新：{} ｜ 已存 開局庫/live_opening_book.json（至少 10 局樣本）", l_files, l_games, l_time)).small().color(egui::Color32::from_rgb(184, 190, 201)));
        ui.add_space(6.0);
        Self::card(ui, |ui| {
            egui::Grid::new("live_book_grid").striped(true).spacing([22.0, 8.0]).show(ui, |ui| {
                for h in ["#", "佈陣", "第 1 步", "戰績", "勝率", "均步", "逃脫/吃藍/誘吃紅"] {
                    ui.label(egui::RichText::new(h).strong().color(egui::Color32::from_rgb(196, 201, 210)));
                }
                ui.end_row();
                if let Some(arr) = self.live_book_data["entries"].as_array() {
                    for (i, r) in arr.iter().enumerate() {
                        ui.label(egui::RichText::new((i + 1).to_string()).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(r["setup"].as_str().unwrap_or("")).strong().color(egui::Color32::from_rgb(255, 255, 255)));
                        ui.label(egui::RichText::new(r["ply1_move"].as_str().unwrap_or("")).monospace().color(egui::Color32::from_rgb(126, 224, 163)));
                        ui.label(egui::RichText::new(format!("{}-{}-{}", r["w"].as_u64().unwrap_or(0), r["l"].as_u64().unwrap_or(0), r["d"].as_u64().unwrap_or(0))).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(format!("{:.1}%", r["win_rate"].as_f64().unwrap_or(0.0))).strong().color(egui::Color32::from_rgb(224, 159, 62)));
                        ui.label(egui::RichText::new(format!("{:.1}", r["avg_plies"].as_f64().unwrap_or(0.0))).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(format!("{}/{}/{}", r["esc"].as_u64().unwrap_or(0), r["blue"].as_u64().unwrap_or(0), r["red"].as_u64().unwrap_or(0))).color(egui::Color32::from_rgb(200, 205, 215)));
                        ui.end_row();
                    }
                }
            });
        });
    }

    fn reload_league_ranking(&mut self) {
        let rdir = self.base_dir.join("棋譜紀錄");
        let Ok(rd) = fs::read_dir(&rdir) else { return; };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().unwrap_or_default().to_string_lossy();
                n.starts_with("league_") && n.ends_with(".txt")
            })
            .collect();
        files.sort();
        let Some(latest) = files.pop() else {
            self.lg_ranking_file.clear();
            self.lg_ranking_meta.clear();
            self.lg_ranking_rows.clear();
            return;
        };
        let fname = latest.file_name().unwrap_or_default().to_string_lossy().to_string();
        let Ok(txt) = fs::read_to_string(&latest) else { return; };
        let mut meta = String::new();
        let mut in_lb = false;
        let mut rows = Vec::new();
        for ln in txt.lines() {
            let s = ln.trim();
            if meta.is_empty() && s.starts_with("時間:") {
                meta = s.to_string();
            }
            if s.starts_with("--- 總戰績排行榜") {
                in_lb = true;
                continue;
            }
            if in_lb {
                if s.is_empty() || s.starts_with("🏆") || s.starts_with("===") {
                    if !rows.is_empty() {
                        break;
                    }
                    continue;
                }
                if let Some((rk_s, rest)) = s.split_once('.') {
                    if let Ok(rk) = rk_s.trim().parse::<usize>() {
                        if let Some((name, rec)) = rest.split_once('|') {
                            let nums: Vec<u32> = rec
                                .split(['-', '(', ')'])
                                .filter_map(|t| t.trim().trim_end_matches(['W', 'L', 'D']).parse::<u32>().ok())
                                .collect();
                            if nums.len() >= 3 {
                                let (w, l, d) = (nums[0], nums[1], nums[2]);
                                let pts = w * 3 + d;
                                let dec = w + l;
                                let wr = if dec > 0 { format!("{:.1}%", w as f64 / dec as f64 * 100.0) } else { "0.0%".to_string() };
                                rows.push((rk, name.trim().to_string(), pts, w, l, d, wr));
                            }
                        }
                    }
                }
            }
        }
        self.lg_ranking_file = fname;
        self.lg_ranking_meta = meta;
        self.lg_ranking_rows = rows;
    }

    fn render_league(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(ui, "11. 巡迴循環聯賽", Some("完賽後自動寫入 league_*.txt 並結算 ATP 積分"));
        Self::card(ui, |ui| {
            Self::draw_excl_picker(ui, &mut self.excl_lg, &self.atp_data, &mut self.atp_top_n);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label("每組局數:");
                ui.add(egui::DragValue::new(&mut self.lg_games).range(2..=100));
                ui.label("時間(ms):");
                ui.add(egui::DragValue::new(&mut self.lg_ms).range(5..=5000));
                if ui.add(egui::Button::new(egui::RichText::new("▶ 開始巡迴聯賽").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                    let bd = self.base_dir.clone();
                    let excl = Self::excl_csv(&self.excl_lg);
                    let (games, ms, workers) = (self.lg_games, self.lg_ms, self.workers);
                    self.start_task(format!("巡迴循環聯賽（每組 {} 局, {}ms）", games, ms), "淘汰賽", move |st, sf| {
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
                            let _ = compute_live_opening_book_json(&bd);
                            let mut s = st.lock().unwrap();
                            s.need_atp_refresh = true;
                            s.need_book_refresh = true;
                            s.push_log("✓ ATP 滾動積分與動態開局庫已自動更新".into());
                        }
                    });
                }
                if ui.button("↻ 重新載入排名").clicked() {
                    self.reload_league_ranking();
                }
            });
        });

        ui.add_space(10.0);
        self.draw_logbox(ui);
        if !self.lg_ranking_rows.is_empty() {
            ui.add_space(10.0);
            Self::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("最新聯賽總戰績排行榜").strong().size(14.0).color(egui::Color32::from_rgb(243, 244, 246)));
                    ui.label(egui::RichText::new(format!("（{} ｜ {}）", self.lg_ranking_file, self.lg_ranking_meta)).small().color(egui::Color32::from_rgb(184, 190, 201)));
                });
                ui.add_space(6.0);
                egui::Grid::new("lg_rank_grid").striped(true).spacing([20.0, 6.0]).min_col_width(42.0).show(ui, |ui| {
                    for h in ["#", "AI", "積分(3/1/0)", "勝-敗-和", "扣和勝率"] {
                        ui.label(egui::RichText::new(h).small().strong().color(egui::Color32::from_rgb(196, 201, 210)));
                    }
                    ui.end_row();
                    for (rk, name, pts, w, l, d, wr) in &self.lg_ranking_rows {
                        let rk_col = match rk {
                            1 => egui::Color32::from_rgb(250, 204, 21),
                            2 => egui::Color32::from_rgb(209, 213, 219),
                            3 => egui::Color32::from_rgb(251, 146, 60),
                            _ => egui::Color32::from_rgb(209, 213, 219),
                        };
                        ui.label(egui::RichText::new(rk.to_string()).strong().color(rk_col));
                        ui.label(egui::RichText::new(name).strong().color(egui::Color32::WHITE));
                        ui.label(egui::RichText::new(pts.to_string()).strong().color(egui::Color32::from_rgb(224, 159, 62)));
                        ui.label(egui::RichText::new(format!("{}-{}-{}", w, l, d)).color(egui::Color32::from_rgb(230, 231, 235)));
                        ui.label(egui::RichText::new(wr).strong().color(egui::Color32::from_rgb(96, 165, 250)));
                        ui.end_row();
                    }
                });
            });
        }
    }

    fn render_analytics(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("12. 棋譜統計分析");
            if ui.button("↻ 重新分析").clicked() {
                self.reload_analytics();
            }
        });
        ui.separator();
        if self.analytics_data.is_null() {
            ui.label("尚未載入統計。");
            return;
        }
        ui.label(format!("已掃描 {} 份棋譜 ｜ 共 {} 局", self.analytics_data["files"].as_u64().unwrap_or(0), self.analytics_data["totalGames"].as_u64().unwrap_or(0)));
        ui.add_space(8.0);
        Self::card(ui, |ui| {
            ui.columns(2, |cols| {
                cols[0].label(egui::RichText::new("結束原因分佈").strong().color(egui::Color32::from_rgb(255, 255, 255)));
                cols[0].add_space(4.0);
                if let Some(arr) = self.analytics_data["reasons"].as_array() {
                    for r in arr {
                        cols[0].label(egui::RichText::new(format!("• {} : {}", r["reason"].as_str().unwrap_or(""), r["count"].as_u64().unwrap_or(0))).color(egui::Color32::from_rgb(230, 231, 235)));
                    }
                }
                cols[1].label(egui::RichText::new("高頻開局第 1 步").strong().color(egui::Color32::from_rgb(255, 255, 255)));
                cols[1].add_space(4.0);
                if let Some(arr) = self.analytics_data["firstMoves"].as_array() {
                    for r in arr {
                        cols[1].label(egui::RichText::new(format!("• {} : {} 次", r["move"].as_str().unwrap_or(""), r["count"].as_u64().unwrap_or(0))).color(egui::Color32::from_rgb(230, 231, 235)));
                    }
                }
            });
        });
        ui.add_space(10.0);
        Self::card(ui, |ui| {
            ui.columns(2, |cols| {
                cols[0].label(egui::RichText::new("常見紅鬼佈陣勝率").strong().color(egui::Color32::from_rgb(255, 255, 255)));
                cols[0].add_space(4.0);
                if let Some(arr) = self.analytics_data["setups"].as_array() {
                    for r in arr {
                        cols[0].label(egui::RichText::new(format!("• {} : {}W-{}L ({:.1}%)", r["setup"].as_str().unwrap_or(""), r["w"].as_u64().unwrap_or(0), r["l"].as_u64().unwrap_or(0), r["wr"].as_f64().unwrap_or(0.0))).color(egui::Color32::from_rgb(230, 231, 235)));
                    }
                }
                cols[1].label(egui::RichText::new("最佳開局＋第一手").strong().color(egui::Color32::from_rgb(255, 255, 255)));
                cols[1].add_space(4.0);
                if let Some(arr) = self.live_book_data["entries"].as_array() {
                    for r in arr {
                        cols[1].label(egui::RichText::new(format!(
                            "• {} + {} : {}W-{}L ({:.1}%)",
                            r["setup"].as_str().unwrap_or(""),
                            r["ply1_move"].as_str().unwrap_or(""),
                            r["w"].as_u64().unwrap_or(0),
                            r["l"].as_u64().unwrap_or(0),
                            r["win_rate"].as_f64().unwrap_or(0.0)
                        )).color(egui::Color32::from_rgb(230, 231, 235)));
                    }
                }
            });
        });
    }

    fn render_swiss(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(ui, "13. 瑞士制正式模擬賽", Some("4/5 輪、奇數補 random、20 局/輪、45s/局（≈450ms/步）、200 步和局、勝3/和1/敗0，完賽自動結算 ATP"));
        Self::card(ui, |ui| {
            Self::draw_excl_picker(ui, &mut self.excl_sw, &self.atp_data, &mut self.atp_top_n);
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("輪數:");
                ui.add(egui::DragValue::new(&mut self.sw_rounds).range(1..=10));
                ui.label("每輪局數:");
                ui.add(egui::DragValue::new(&mut self.sw_games).range(2..=100));
                ui.label("每步時間(ms):");
                ui.add(egui::DragValue::new(&mut self.sw_ms).range(5..=5000));
                ui.label("連跑屆數:");
                ui.add(egui::DragValue::new(&mut self.sw_repeat).range(1..=50));
                if ui.add(egui::Button::new(egui::RichText::new("▶ 開始瑞士制模擬").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                    let bd = self.base_dir.clone();
                    let excl = Self::excl_csv(&self.excl_sw);
                    let (rounds, games, ms, workers, repeat) = (self.sw_rounds, self.sw_games, self.sw_ms, self.workers, self.sw_repeat.max(1));
                    let title = if repeat > 1 {
                        format!("瑞士制模擬賽 × {} 屆（{} 輪 × {} 局, {}ms）", repeat, rounds, games, ms)
                    } else {
                        format!("瑞士制正式模擬賽（{} 輪 × {} 局, {}ms）", rounds, games, ms)
                    };
                    self.start_task(title, "淘汰賽", move |st, sf| {
                        for idx in 1..=repeat {
                            if sf.load(Ordering::SeqCst) { break; }
                            if repeat > 1 {
                                let mut s = st.lock().unwrap();
                                s.push_log(format!("\n========== 第 {}/{} 屆瑞士制模擬賽 ==========", idx, repeat));
                            }
                            let st_l = Arc::clone(&st);
                            let mut cb = |line: String| {
                                let mut s = st_l.lock().unwrap();
                                if line.contains("總冠軍") {
                                    let tag = if repeat > 1 {
                                        format!("第 {}/{} 屆瑞士制冠軍", idx, repeat)
                                    } else {
                                        "瑞士制冠軍出爐".into()
                                    };
                                    s.push_event("淘汰賽", tag, line.trim().to_string());
                                }
                                s.push_log(line);
                            };
                            run_swiss_cb(&bd, &excl, rounds, games, ms, workers, &sf, &mut cb);
                            if !sf.load(Ordering::SeqCst) {
                                let _ = compute_atp_json(&bd, 12, false);
                                let _ = compute_live_opening_book_json(&bd);
                                let mut s = st.lock().unwrap();
                                s.need_atp_refresh = true;
                                s.need_book_refresh = true;
                                s.push_log("✓ ATP 滾動積分與動態開局庫已自動更新".into());
                            }
                        }
                        if repeat > 1 && !sf.load(Ordering::SeqCst) {
                            let mut s = st.lock().unwrap();
                            s.push_log(format!("\n✓ 全部 {} 屆瑞士制模擬賽皆已完成！", repeat));
                        }
                    });
                }
            });
        });
        ui.add_space(10.0);
        self.draw_logbox(ui);
    }

    fn render_nba(&mut self, ui: &mut egui::Ui) {
        Self::draw_heading(
            ui,
            "14. NBA 升降級聯賽（完全獨立）",
            Some("初始分級依 ATP → Div 1 東/西區例行賽＋附加賽＋Bo7 季後賽 → 季末與 Div 2 升降級（不計入 ATP）"),
        );
        Self::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("例行賽局數:");
                ui.add(egui::DragValue::new(&mut self.nba_reg_games).range(2..=40));
                ui.label("季後賽每戰局數:");
                ui.add(egui::DragValue::new(&mut self.nba_po_games).range(2..=40));
                ui.label("升降隊數:");
                ui.add(egui::DragValue::new(&mut self.nba_promo_n).range(1..=6));
                ui.label("時間(ms):");
                ui.add(egui::DragValue::new(&mut self.nba_ms).range(5..=5000));
                ui.label("連跑季數:");
                ui.add(egui::DragValue::new(&mut self.nba_repeat).range(1..=20));
                if ui.button("↻ 依 ATP 重置 (本盟8/發展16)").clicked() {
                    self.nba_state = init_nba_from_atp(&self.base_dir, "");
                    self.reload_atp();
                }
                if ui.add(egui::Button::new(egui::RichText::new(format!("▶ 開打第 {} 季", self.nba_state.season)).color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(59, 130, 246))).clicked() {
                    let bd = self.base_dir.clone();
                    let excl = String::new();
                    let (reg_g, po_g, ms, promo_n, workers, repeat) = (
                        self.nba_reg_games,
                        self.nba_po_games,
                        self.nba_ms,
                        self.nba_promo_n,
                        self.workers,
                        self.nba_repeat.max(1),
                    );
                    let title = if repeat > 1 {
                        format!("NBA 升降級聯賽 × {} 季（{}ms）", repeat, ms)
                    } else {
                        format!("NBA 升降級聯賽 第 {} 季（{}ms）", self.nba_state.season, ms)
                    };
                    self.start_task(title, "淘汰賽", move |st, sf| {
                        for idx in 1..=repeat {
                            if sf.load(Ordering::SeqCst) { break; }
                            if repeat > 1 {
                                let mut s = st.lock().unwrap();
                                s.push_log(format!("\n========== 連續賽季 {}/{} ==========", idx, repeat));
                            }
                            let st_l = Arc::clone(&st);
                            let mut cb = |line: String| {
                                let mut s = st_l.lock().unwrap();
                                if line.contains("總冠軍：") {
                                    s.push_event("淘汰賽", "NBA 總冠軍出爐".into(), line.trim().to_string());
                                }
                                s.push_log(line);
                            };
                            run_nba_season_cb(&bd, &excl, reg_g, po_g, ms, promo_n, workers, &sf, &mut cb);
                            let mut s = st.lock().unwrap();
                            s.need_book_refresh = true;
                        }
                    });
                }
            });
        });

        // Always keep division display synced when idle
        if !self.state.lock().unwrap().is_tab_running(View::Nba) {
            let fresh = load_nba_state(&self.base_dir);
            if fresh.season != self.nba_state.season || fresh.history.len() != self.nba_state.history.len() {
                self.nba_state = fresh;
            }
        }

        ui.add_space(10.0);
        ui.columns(2, |cols| {
            Self::card(&mut cols[0], |ui| {
                ui.label(egui::RichText::new(format!("Div 1 · NBA 本盟（{} 隊）", self.nba_state.div1.len())).strong().color(egui::Color32::from_rgb(96, 165, 250)));
                ui.add_space(4.0);
                if self.nba_state.div1.is_empty() {
                    ui.label(egui::RichText::new("尚未初始化，請點「依 ATP 重置初始分級」或直接開打").small().color(egui::Color32::from_rgb(156, 163, 175)));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for k in &self.nba_state.div1 {
                            ui.label(egui::RichText::new(format!(" {} ", k)).strong().color(egui::Color32::WHITE).background_color(egui::Color32::from_rgb(31, 51, 82)));
                        }
                    });
                }
            });
            Self::card(&mut cols[1], |ui| {
                ui.label(egui::RichText::new(format!("Div 2 · 發展聯盟（{} 隊）", self.nba_state.div2.len())).strong().color(egui::Color32::from_rgb(253, 186, 116)));
                ui.add_space(4.0);
                if self.nba_state.div2.is_empty() {
                    ui.label(egui::RichText::new("（無隊伍）").small().color(egui::Color32::from_rgb(156, 163, 175)));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for k in &self.nba_state.div2 {
                            ui.label(egui::RichText::new(format!(" {} ", k)).color(egui::Color32::from_rgb(230, 231, 235)).background_color(egui::Color32::from_rgb(47, 50, 57)));
                        }
                    });
                }
            });
        });

        if !self.nba_state.history.is_empty() {
            ui.add_space(10.0);
            Self::card(ui, |ui| {
                ui.label(egui::RichText::new("歷屆總冠軍與升降級紀錄（獨立存檔 nba_league_state.json）").strong().color(egui::Color32::from_rgb(243, 244, 246)));
                ui.add_space(4.0);
                egui::Grid::new("nba_hist_grid").striped(true).spacing([18.0, 6.0]).show(ui, |ui| {
                    for h in ["季數", "總冠軍", "亞軍", "⬆ 升級", "⬇ 降級"] {
                        ui.label(egui::RichText::new(h).small().strong().color(egui::Color32::from_rgb(196, 201, 210)));
                    }
                    ui.end_row();
                    for r in self.nba_state.history.iter().take(12) {
                        ui.label(format!("S{}", r.season));
                        ui.label(egui::RichText::new(&r.champion).strong().color(egui::Color32::from_rgb(224, 159, 62)));
                        ui.label(&r.runner_up);
                        ui.label(egui::RichText::new(r.promoted.join(", ")).small().color(egui::Color32::from_rgb(74, 222, 128)));
                        ui.label(egui::RichText::new(r.relegated.join(", ")).small().color(egui::Color32::from_rgb(248, 113, 113)));
                        ui.end_row();
                    }
                });
            });
        }

        ui.add_space(10.0);
        self.draw_logbox(ui);
    }
}

fn setup_style_and_fonts(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    let bg = egui::Color32::from_rgb(23, 24, 27);         // #17181b
    let panel = egui::Color32::from_rgb(31, 32, 36);      // #1f2024
    let panel2 = egui::Color32::from_rgb(38, 40, 46);     // #26282e
    let line = egui::Color32::from_rgb(50, 53, 61);       // #32353d
    let text = egui::Color32::from_rgb(230, 231, 235);    // #e6e7eb
    let accent = egui::Color32::from_rgb(59, 130, 246);   // #3b82f6
    let hover = egui::Color32::from_rgb(47, 50, 57);      // #2f3239
    let r = egui::Rounding::same(3.0);

    visuals.dark_mode = true;
    visuals.panel_fill = bg;
    visuals.window_fill = panel;
    visuals.extreme_bg_color = egui::Color32::from_rgb(18, 19, 22); // #121316
    visuals.faint_bg_color = egui::Color32::from_rgb(28, 29, 33);   // #1c1d21
    visuals.code_bg_color = egui::Color32::from_rgb(18, 19, 22);
    visuals.override_text_color = Some(text);
    visuals.selection.bg_fill = accent;
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
    visuals.window_stroke = egui::Stroke::new(1.0_f32, line);
    visuals.window_rounding = r;

    visuals.widgets.noninteractive.bg_fill = panel;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, line);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, text);
    visuals.widgets.noninteractive.rounding = r;

    visuals.widgets.inactive.bg_fill = panel2;
    visuals.widgets.inactive.weak_bg_fill = panel2;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, line);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text);
    visuals.widgets.inactive.rounding = r;

    visuals.widgets.hovered.bg_fill = hover;
    visuals.widgets.hovered.weak_bg_fill = hover;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(86, 91, 103));
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
    visuals.widgets.hovered.rounding = r;

    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(31, 51, 82); // #1f3352
    visuals.widgets.active.weak_bg_fill = egui::Color32::from_rgb(31, 51, 82);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, accent);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
    visuals.widgets.active.rounding = r;

    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals(visuals);

    // Load macOS system CJK font so Traditional Chinese (`甲乙丙丁戊己庚辛` + UI) renders crisply
    let candidates = [
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = fs::read(Path::new(path)) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert("cjk".to_owned(), egui::FontData::from_owned(bytes));
            fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "cjk".to_owned());
            fonts.families.entry(egui::FontFamily::Monospace).or_default().push("cjk".to_owned());
            ctx.set_fonts(fonts);
            break;
        }
    }
}

pub fn run_native_gui(base_dir: PathBuf) {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 820.0])
            .with_min_inner_size([980.0, 620.0])
            .with_title("Geister Hub"),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Geister Hub",
        options,
        Box::new(move |cc| Ok(Box::new(GeisterApp::new(cc, base_dir)))),
    );
}
