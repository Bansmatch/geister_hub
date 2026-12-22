//! Interactive Replay Viewer for 棋譜紀錄/*.txt.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const INIT_POS: [(i32, i32); 8] = [
    (1, 4), (2, 4), (3, 4), (4, 4),
    (1, 5), (2, 5), (3, 5), (4, 5),
];

#[derive(Clone, Copy)]
struct Piece {
    x: i32,
    y: i32,
    color: char,
    alive: bool,
    escaped: bool,
}

struct ParsedGame {
    header: String,
    p1_set: String,
    p2_set: String,
    moves: Vec<(usize, usize, char, String, Option<char>, bool)>, // (ply, turn, piece_ch, dir, captured, escape)
}

fn dir_delta(d: &str) -> Option<(i32, i32)> {
    match d {
        "NORTH" | "N" => Some((0, -1)),
        "SOUTH" | "S" => Some((0, 1)),
        "WEST" | "W" => Some((-1, 0)),
        "EAST" | "E" => Some((1, 0)),
        _ => None,
    }
}

pub fn list_replay_files(replay_dir: &Path) -> Vec<PathBuf> {
    list_replays(replay_dir)
}

pub fn parse_games_json(path: &Path) -> String {
    let games = parse_games(path);
    let out: Vec<String> = games
        .iter()
        .map(|g| {
            let mvs: Vec<String> = g
                .moves
                .iter()
                .map(|(ply, t, p, d, cap, esc)| {
                    let cap_s = match cap {
                        Some(c) => format!("\"{}\"", c),
                        None => "null".to_string(),
                    };
                    format!(
                        "{{\"ply\":{},\"t\":{},\"p\":\"{}\",\"d\":\"{}\",\"cap\":{},\"esc\":{}}}",
                        ply, t, p, d, cap_s, esc
                    )
                })
                .collect();
            format!(
                "{{\"header\":\"{}\",\"p1Set\":\"{}\",\"p2Set\":\"{}\",\"moves\":[{}]}}",
                crate::web::json_escape(&g.header),
                crate::web::json_escape(&g.p1_set),
                crate::web::json_escape(&g.p2_set),
                mvs.join(",")
            )
        })
        .collect();
    format!("[{}]", out.join(","))
}

fn list_replays(replay_dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(replay_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt"))
        .collect();
    files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    files
}

fn parse_games(path: &Path) -> Vec<ParsedGame> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return vec![],
    };
    let mut games = Vec::new();
    let mut cur: Option<ParsedGame> = None;

    for raw in text.lines() {
        let s = raw.trim();
        if s.starts_with("--- Game ") || s.starts_with("--- [加賽 ") {
            if let Some(g) = cur.take() {
                games.push(g);
            }
            cur = Some(ParsedGame {
                header: s.trim_matches('-').trim().to_string(),
                p1_set: String::new(),
                p2_set: String::new(),
                moves: Vec::new(),
            });
        } else if let Some(ref mut g) = cur {
            if s.starts_with("SET P1(red)=") {
                for part in s.split('|') {
                    let p = part.trim();
                    if let Some(v) = p.strip_prefix("SET P1(red)=") {
                        g.p1_set = v.trim().to_string();
                    } else if let Some(v) = p.strip_prefix("P2(red)=") {
                        g.p2_set = v.trim().to_string();
                    }
                }
            } else if let Some(rest) = s.strip_prefix("Ply ") {
                if let Some((ply_s, body)) = rest.split_once(':') {
                    let ply: usize = ply_s.trim().parse().unwrap_or(0);
                    let body = body.trim();
                    let turn = if body.starts_with("P1 ") { 0 } else if body.starts_with("P2 ") { 1 } else { continue };
                    let after_p = &body[3..];
                    let escape = after_p.contains("ESCAPE!");
                    let captured = if after_p.contains("(captured R)") {
                        Some('R')
                    } else if after_p.contains("(captured B)") {
                        Some('B')
                    } else {
                        None
                    };
                    let mv_token = after_p.split_whitespace().next().unwrap_or("");
                    if let Some((pch_s, dstr)) = mv_token.split_once(',') {
                        if let Some(pch) = pch_s.chars().next() {
                            g.moves.push((ply, turn, pch.to_ascii_uppercase(), dstr.to_ascii_uppercase(), captured, escape));
                        }
                    }
                }
            }
        }
    }
    if let Some(g) = cur {
        games.push(g);
    }
    games
}

fn board_at_step(game: &ParsedGame, step: usize) -> ([[Piece; 8]; 2], String) {
    let mut players = [[Piece { x: 0, y: 0, color: 'B', alive: false, escaped: false }; 8]; 2];
    for (p_idx, reds) in [game.p1_set.as_str(), game.p2_set.as_str()].iter().enumerate() {
        for i in 0..8 {
            let ch = (b'A' + i as u8) as char;
            players[p_idx][i] = Piece {
                x: INIT_POS[i].0,
                y: INIT_POS[i].1,
                color: if reds.contains(ch) { 'R' } else { 'B' },
                alive: true,
                escaped: false,
            };
        }
    }
    let mut last_desc = "初始佈陣".to_string();
    let limit = step.min(game.moves.len());
    for &(ply, turn, pch, ref dir, cap, esc) in &game.moves[..limit] {
        let pi = (pch as u8).wrapping_sub(b'A') as usize;
        if pi >= 8 {
            continue;
        }
        let (dx, dy) = match dir_delta(dir) {
            Some(d) => d,
            None => continue,
        };
        if esc {
            players[turn][pi].escaped = true;
            last_desc = format!("Ply {}: P{} {},{} -> 逃脫獲勝！", ply, turn + 1, pch, dir);
            break;
        }
        let nx = players[turn][pi].x + dx;
        let ny = players[turn][pi].y + dy;
        players[turn][pi].x = nx;
        players[turn][pi].y = ny;
        let ox = 5 - nx;
        let oy = 5 - ny;
        for op in &mut players[1 - turn] {
            if op.alive && op.x == ox && op.y == oy {
                op.alive = false;
                break;
            }
        }
        let cap_s = match cap {
            Some('R') => " [吃掉紅鬼 R]",
            Some('B') => " [吃掉藍鬼 B]",
            _ => "",
        };
        last_desc = format!("Ply {}: P{} {},{}{}", ply, turn + 1, pch, dir, cap_s);
    }
    (players, last_desc)
}

fn render_board(players: &[[Piece; 8]; 2], desc: &str, step: usize, total: usize) {
    let mut grid = vec![vec![" . ".to_string(); 6]; 6];
    for i in 0..8 {
        let p = players[0][i];
        if p.alive && !p.escaped {
            grid[p.y as usize][p.x as usize] = format!("{}{}", (b'A' + i as u8) as char, p.color);
        }
        let q = players[1][i];
        if q.alive && !q.escaped {
            grid[(5 - q.y) as usize][(5 - q.x) as usize] = format!("{}{}", (b'a' + i as u8) as char, q.color.to_ascii_lowercase());
        }
    }
    let p1_b = players[0].iter().filter(|p| p.alive && p.color == 'B').count();
    let p1_r = players[0].iter().filter(|p| p.alive && p.color == 'R').count();
    let p2_b = players[1].iter().filter(|p| p.alive && p.color == 'B').count();
    let p2_r = players[1].iter().filter(|p| p.alive && p.color == 'R').count();

    println!("\n[{}/{}] {}", step, total, desc);
    println!("  P2 (上方, 小寫): 藍={} 紅={}", p2_b, p2_r);
    println!("     0   1   2   3   4   5");
    println!("   +---+---+---+---+---+---+");
    for (y, row) in grid.iter().enumerate() {
        let line: Vec<String> = row.iter().map(|c| format!("{:>3}", c)).collect();
        println!(" {} |{}|", y, line.join("|"));
    }
    println!("   +---+---+---+---+---+---+");
    println!("  P1 (下方, 大寫): 藍={} 紅={}", p1_b, p1_r);
}

fn prompt(msg: &str) -> String {
    print!("{}", msg);
    let _ = io::stdout().flush();
    let mut s = String::new();
    let _ = io::stdin().read_line(&mut s);
    s.trim().to_string()
}

pub fn run_replay_viewer(base_dir: &Path) {
    let replay_dir = base_dir.join("棋譜紀錄");
    let files = list_replays(&replay_dir);
    if files.is_empty() {
        println!("找不到任何棋譜檔：{}", replay_dir.display());
        return;
    }

    println!("\n=== 棋譜檢視器（最新 20 份）===");
    let show = files.len().min(20);
    for (i, p) in files[..show].iter().enumerate() {
        println!("  {:2}. {}", i + 1, p.file_name().unwrap_or_default().to_string_lossy());
    }
    let choice = prompt(&format!("請選擇棋譜編號 [1-{}，Enter=1，q=離開]: ", show));
    if choice.eq_ignore_ascii_case("q") {
        return;
    }
    let fidx = if choice.is_empty() {
        0
    } else {
        match choice.parse::<usize>() {
            Ok(n) if n >= 1 && n <= show => n - 1,
            _ => {
                println!("編號無效。");
                return;
            }
        }
    };

    let games = parse_games(&files[fidx]);
    if games.is_empty() {
        println!("此檔案未解析到任何對局棋譜。");
        return;
    }

    println!("\n此檔案共 {} 局（顯示前 25 局）：", games.len());
    for (i, g) in games.iter().take(25).enumerate() {
        println!("  {:3}. {} ({} 步)", i + 1, g.header, g.moves.len());
    }
    let g_choice = prompt(&format!("請選擇局數 [1-{}，Enter=1]: ", games.len()));
    let gidx = if g_choice.is_empty() {
        0
    } else {
        match g_choice.parse::<usize>() {
            Ok(n) if n >= 1 && n <= games.len() => n - 1,
            _ => {
                println!("局數無效。");
                return;
            }
        }
    };

    let game = &games[gidx];
    println!("\n載入：{}", game.header);
    println!("P1 紅鬼={} | P2 紅鬼={}", game.p1_set, game.p2_set);
    println!("操作：Enter/n=下一步 | p=上一步 | j N=跳至第 N 步 | e=終局 | q=離開");

    let mut step = 0usize;
    loop {
        let (board, desc) = board_at_step(game, step);
        render_board(&board, &desc, step, game.moves.len());
        let cmd = prompt("指令 > ");
        if cmd.eq_ignore_ascii_case("q") {
            break;
        } else if cmd.is_empty() || cmd.eq_ignore_ascii_case("n") {
            if step < game.moves.len() {
                step += 1;
            }
        } else if cmd.eq_ignore_ascii_case("p") {
            step = step.saturating_sub(1);
        } else if cmd.eq_ignore_ascii_case("e") {
            step = game.moves.len();
        } else if let Some(rest) = cmd.strip_prefix("j ") {
            if let Ok(n) = rest.trim().parse::<usize>() {
                step = n.min(game.moves.len());
            }
        }
    }
}
