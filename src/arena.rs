//! Native Rust Geister STDIO Referee & Parallel Match Runner.

use crate::roster::AiCmd;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const INIT_POS: [(i32, i32); 8] = [
    (1, 4), (2, 4), (3, 4), (4, 4),
    (1, 5), (2, 5), (3, 5), (4, 5),
];

#[derive(Clone, Copy)]
struct Piece {
    x: i32,
    y: i32,
    color: char, // 'R' or 'B'
    alive: bool,
    escaped: bool,
}

struct AiProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl AiProcess {
    fn spawn(cmd: &AiCmd) -> Result<Self, String> {
        let mut child = Command::new(&cmd.bin)
            .args(&cmd.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("無法啟動 {}: {}", cmd.bin.display(), e))?;
        let stdin = child.stdin.take().ok_or("無法取得 stdin")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("無法取得 stdout")?);
        Ok(Self { child, stdin, stdout })
    }

    fn send(&mut self, msg: &str) -> Result<(), String> {
        writeln!(self.stdin, "{}", msg).map_err(|e| e.to_string())?;
        self.stdin.flush().map_err(|e| e.to_string())
    }

    fn recv_nonempty(&mut self) -> Result<String, String> {
        let mut line = String::new();
        loop {
            line.clear();
            let n = self.stdout.read_line(&mut line).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("AI 程序意外結束".to_string());
            }
            let s = line.trim();
            if !s.is_empty() {
                return Ok(s.to_string());
            }
        }
    }
}

impl Drop for AiProcess {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "/exit");
        let _ = self.stdin.flush();
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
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

fn format_board(me: &[Piece; 8], opp: &[Piece; 8]) -> String {
    let mut s = String::with_capacity(48);
    for p in me {
        if p.escaped {
            s.push_str("88");
            s.push(p.color);
        } else if !p.alive {
            s.push_str("99");
            s.push(p.color.to_ascii_lowercase());
        } else {
            s.push_str(&format!("{}{}{}", p.x, p.y, p.color));
        }
    }
    for p in opp {
        if p.escaped {
            s.push_str("88");
            s.push(p.color.to_ascii_lowercase());
        } else if !p.alive {
            s.push_str("99");
            s.push(p.color.to_ascii_lowercase());
        } else {
            s.push_str(&format!("{}{}u", 5 - p.x, 5 - p.y));
        }
    }
    s
}

fn parse_set(resp: &str) -> Option<String> {
    if !resp.starts_with("SET:") || resp.len() < 8 {
        return None;
    }
    let mut chars: Vec<char> = resp[4..8].to_ascii_uppercase().chars().collect();
    if chars.len() != 4 || !chars.iter().all(|c| ('A'..='H').contains(c)) {
        return None;
    }
    chars.sort_unstable();
    chars.dedup();
    if chars.len() != 4 {
        return None;
    }
    Some(chars.into_iter().collect())
}

#[derive(Clone)]
pub struct GameOutcome {
    /// 0 = draw, 1 = cmd1 won, 2 = cmd2 won
    pub winner: u8,
    pub reason: String,
    pub plies: usize,
    pub record: Vec<String>,
}

pub fn play_game(cmd1: &AiCmd, cmd2: &AiCmd, max_ply: usize, swap: bool, keep_record: bool) -> GameOutcome {
    let (c0, c1) = if swap { (cmd2, cmd1) } else { (cmd1, cmd2) };
    let mut ai0 = match AiProcess::spawn(c0) {
        Ok(p) => p,
        Err(e) => return GameOutcome { winner: if swap { 1 } else { 2 }, reason: format!("SpawnFail:{}", e), plies: 0, record: vec![] },
    };
    let mut ai1 = match AiProcess::spawn(c1) {
        Ok(p) => p,
        Err(e) => return GameOutcome { winner: if swap { 2 } else { 1 }, reason: format!("SpawnFail:{}", e), plies: 0, record: vec![] },
    };

    let mut players = [[Piece { x: 0, y: 0, color: 'B', alive: false, escaped: false }; 8]; 2];
    let mut set_strs = [String::new(), String::new()];

    for idx in 0..2 {
        let ai = if idx == 0 { &mut ai0 } else { &mut ai1 };
        if ai.send("SET?").is_err() {
            let w = if idx == 0 { 2 } else { 1 };
            return GameOutcome { winner: if swap { 3 - w } else { w }, reason: "SetSendErr".into(), plies: 0, record: vec![] };
        }
        let resp = match ai.recv_nonempty() {
            Ok(r) => r,
            Err(_) => {
                let w = if idx == 0 { 2 } else { 1 };
                return GameOutcome { winner: if swap { 3 - w } else { w }, reason: "SetRecvErr".into(), plies: 0, record: vec![] };
            }
        };
        let reds = match parse_set(&resp) {
            Some(s) => s,
            None => {
                let w = if idx == 0 { 2 } else { 1 };
                return GameOutcome { winner: if swap { 3 - w } else { w }, reason: "InvalidSet".into(), plies: 0, record: vec![] };
            }
        };
        let _ = ai.send("OK ");
        for i in 0..8 {
            let ch = (b'A' + i as u8) as char;
            players[idx][i] = Piece {
                x: INIT_POS[i].0,
                y: INIT_POS[i].1,
                color: if reds.contains(ch) { 'R' } else { 'B' },
                alive: true,
                escaped: false,
            };
        }
        set_strs[idx] = reds;
    }

    let mut record = Vec::new();
    if keep_record {
        record.push(format!("SET P1(red)={} | P2(red)={}", set_strs[0], set_strs[1]));
    }

    let mut turn: usize = 0;
    let mut winner: u8 = 0;
    let mut reason = String::from("GamePlyLimitDraw");
    let mut final_ply = max_ply;

    for ply in 1..=max_ply {
        let board_str = format_board(&players[turn], &players[1 - turn]);
        let ai = if turn == 0 { &mut ai0 } else { &mut ai1 };
        if ai.send(&format!("MOV?{}", board_str)).is_err() {
            winner = if turn == 0 { 2 } else { 1 };
            reason = "MoveSendErr".into();
            final_ply = ply;
            break;
        }
        let resp = match ai.recv_nonempty() {
            Ok(r) => r,
            Err(_) => {
                winner = if turn == 0 { 2 } else { 1 };
                reason = "MoveRecvErr".into();
                final_ply = ply;
                break;
            }
        };
        if !resp.starts_with("MOV:") {
            winner = if turn == 0 { 2 } else { 1 };
            reason = "InvalidMoveFormat".into();
            final_ply = ply;
            break;
        }
        let parts: Vec<&str> = resp[4..].trim().split(',').collect();
        if parts.len() != 2 {
            winner = if turn == 0 { 2 } else { 1 };
            reason = "InvalidMoveParse".into();
            final_ply = ply;
            break;
        }
        let pch = parts[0].trim().to_ascii_uppercase();
        let dstr = parts[1].trim().to_ascii_uppercase();
        let piece_idx = pch.bytes().next().map(|b| (b as i32) - (b'A' as i32)).unwrap_or(-1);
        let (dx, dy) = match dir_delta(&dstr) {
            Some(d) => d,
            None => {
                winner = if turn == 0 { 2 } else { 1 };
                reason = "InvalidDir".into();
                final_ply = ply;
                break;
            }
        };
        if !(0..8).contains(&piece_idx) || !players[turn][piece_idx as usize].alive {
            winner = if turn == 0 { 2 } else { 1 };
            reason = "IllegalPiece".into();
            final_ply = ply;
            break;
        }

        let pi = piece_idx as usize;
        let px = players[turn][pi].x;
        let py = players[turn][pi].y;
        let pcol = players[turn][pi].color;

        if pcol == 'B' && ((px == 0 && py == 0 && dx == -1) || (px == 5 && py == 0 && dx == 1)) {
            players[turn][pi].escaped = true;
            winner = (turn + 1) as u8;
            reason = "ChessEscape".into();
            final_ply = ply;
            if keep_record {
                record.push(format!("Ply {}: P{} {},{} -> ESCAPE!", ply, turn + 1, pch, dstr));
            }
            break;
        }

        let nx = px + dx;
        let ny = py + dy;
        if !(0..6).contains(&nx) || !(0..6).contains(&ny) {
            winner = if turn == 0 { 2 } else { 1 };
            reason = "OutOfBounds".into();
            final_ply = ply;
            break;
        }
        if players[turn].iter().any(|op| op.alive && op.x == nx && op.y == ny) {
            winner = if turn == 0 { 2 } else { 1 };
            reason = "SelfCapture".into();
            final_ply = ply;
            break;
        }

        players[turn][pi].x = nx;
        players[turn][pi].y = ny;

        let ox = 5 - nx;
        let oy = 5 - ny;
        let mut captured_col: Option<char> = None;
        for op in &mut players[1 - turn] {
            if op.alive && op.x == ox && op.y == oy {
                op.alive = false;
                captured_col = Some(op.color);
                break;
            }
        }
        if keep_record {
            let cap_tag = match captured_col {
                Some(c) => format!(" (captured {})", c),
                None => String::new(),
            };
            record.push(format!("Ply {}: P{} {},{}{}", ply, turn + 1, pch, dstr, cap_tag));
        }

        let opp_blues = players[1 - turn].iter().filter(|op| op.alive && op.color == 'B').count();
        let opp_reds = players[1 - turn].iter().filter(|op| op.alive && op.color == 'R').count();
        if opp_blues == 0 {
            winner = (turn + 1) as u8;
            reason = "NoBlueGhost".into();
            final_ply = ply;
            break;
        }
        if opp_reds == 0 {
            winner = ((1 - turn) + 1) as u8;
            reason = "NoRedGhost".into();
            final_ply = ply;
            break;
        }

        let ack = match captured_col {
            None => "OK ",
            Some('R') => "OKR",
            Some(_) => "OKB",
        };
        let ai = if turn == 0 { &mut ai0 } else { &mut ai1 };
        let _ = ai.send(ack);
        turn = 1 - turn;
    }

    let b0 = format_board(&players[0], &players[1]);
    let b1 = format_board(&players[1], &players[0]);
    let _ = ai0.send(&match winner {
        0 => format!("DRW:{}", b0),
        1 => format!("WON:{}", b0),
        _ => format!("LST:{}", b0),
    });
    let _ = ai1.send(&match winner {
        0 => format!("DRW:{}", b1),
        2 => format!("WON:{}", b1),
        _ => format!("LST:{}", b1),
    });

    if swap && (winner == 1 || winner == 2) {
        winner = 3 - winner;
    }
    GameOutcome { winner, reason, plies: final_ply, record }
}

/// Runs `games` games in parallel across `workers` OS threads using `std::thread::scope`.
pub fn play_series(cmd1: &AiCmd, cmd2: &AiCmd, games: usize, workers: usize, keep_record: bool) -> Vec<GameOutcome> {
    let workers = workers.max(1).min(games.max(1));
    let mut results = vec![None; games];
    let chunk_size = (games + workers - 1) / workers;

    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for (wi, slot) in results.chunks_mut(chunk_size).enumerate() {
            let start_g = wi * chunk_size;
            handles.push(s.spawn(move || {
                for (offset, dst) in slot.iter_mut().enumerate() {
                    let g = start_g + offset + 1;
                    let swap = g % 2 == 0;
                    *dst = Some(play_game(cmd1, cmd2, 200, swap, keep_record));
                }
            }));
        }
        for h in handles {
            let _ = h.join();
        }
    });

    results.into_iter().flatten().collect()
}

pub fn count_wld(outcomes: &[GameOutcome]) -> (usize, usize, usize) {
    let mut w1 = 0;
    let mut w2 = 0;
    let mut d = 0;
    for o in outcomes {
        match o.winner {
            1 => w1 += 1,
            2 => w2 += 1,
            _ => d += 1,
        }
    }
    (w1, w2, d)
}
