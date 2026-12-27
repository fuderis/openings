//! Небольшой соперник для свободной игры: alpha-beta на 3 полухода, взятия и немного случайности.
use shakmaty::{fen::Fen, uci::Uci, Chess, EnPassantMode, Move, Position, Role};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn value(r: Role) -> i32 {
    match r { Role::Pawn => 100, Role::Knight => 310, Role::Bishop => 330, Role::Rook => 500, Role::Queen => 900, Role::King => 0 }
}

/// Оценка с точки зрения того, чей ход: материал и активность.
fn evaluate(p: &Chess) -> i32 {
    let mut score = 0;
    for sq in p.board().occupied() {
        let piece = p.board().piece_at(sq).unwrap();
        let (f, mut r) = (u32::from(sq.file()) as i32, u32::from(sq.rank()) as i32);
        if piece.color.is_black() { r = 7 - r; }
        let center = 6 - (2 * f - 7).abs() / 2 - (2 * r - 7).abs() / 2;
        let place = match piece.role {
            Role::Pawn => r * 6 + if (3..=4).contains(&f) { r * 6 } else { 0 },
            Role::Knight => center * 10,
            Role::Bishop => center * 5 + if r == 0 { -15 } else { 0 },
            Role::King => if r == 0 && !(3..=5).contains(&f) { 40 } else { -center * 8 - r * 10 },
            Role::Queen => center * 2,
            Role::Rook => if r == 6 { 20 } else { 0 },
        };
        score += (value(piece.role) + place) * if piece.color == p.turn() { 1 } else { -1 };
    }
    score
}

fn search(p: &Chess, depth: i32, mut alpha: i32, beta: i32) -> i32 {
    let mut moves = p.legal_moves();
    if moves.is_empty() { return if p.is_check() { -30000 - depth } else { 0 }; }
    if p.is_insufficient_material() { return 0; }
    if depth <= 0 {
        // Досчитываем только взятия, чтобы не бросать фигуры под бой.
        let stand = evaluate(p);
        if stand >= beta || depth < -4 { return stand; }
        alpha = alpha.max(stand);
        moves.retain(|m| m.is_capture());
    }
    moves.sort_by_key(|m| -m.capture().map_or(0, |c| 10 * value(c) - value(m.role())));
    for m in &moves {
        let mut next = p.clone();
        next.play_unchecked(m);
        let score = -search(&next, depth - 1, -beta, -alpha);
        if score >= beta { return score; }
        alpha = alpha.max(score);
    }
    alpha
}

pub fn best_move(p: &Chess, mut seed: u64) -> Option<Move> {
    p.legal_moves().into_iter().max_by_key(|m| {
        let mut next = p.clone();
        next.play_unchecked(m);
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        // Шум ±30 сотых пешки: партии не повторяются, а игра остаётся человеческой.
        -search(&next, 2, -40000, 40000) + ((seed >> 33) % 61) as i32 - 30
    })
}

/// Сильнейший ход и оценка (в сотых пешки, для того, чей ход).
/// Берёт Stockfish, если он установлен, иначе считает сам на 4 полухода.
pub fn analyse(p: &Chess) -> Option<(Move, i32)> {
    stockfish(p).or_else(|| {
        p.legal_moves().into_iter().map(|m| {
            let mut next = p.clone();
            next.play_unchecked(&m);
            let score = -search(&next, 3, -40000, 40000);
            (m, score)
        }).max_by_key(|x| x.1)
    })
}

fn stockfish(p: &Chess) -> Option<(Move, i32)> {
    let mut child = ["stockfish", "/usr/games/stockfish", "./stockfish"].iter().find_map(|path|
        Command::new(path).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok())?;
    let mut input = child.stdin.take()?;
    let fen = Fen::from_position(p.clone(), EnPassantMode::Legal);
    writeln!(input, "position fen {fen}\ngo movetime 400").ok()?;
    let mut score = 0;
    let mut found = None;
    for line in BufReader::new(child.stdout.take()?).lines().map_while(Result::ok) {
        let words: Vec<&str> = line.split_whitespace().collect();
        if let Some(i) = words.iter().position(|&w| w == "score") {
            let n: i32 = words.get(i + 2).and_then(|x| x.parse().ok()).unwrap_or(0);
            score = if words.get(i + 1) == Some(&"mate") { n.signum() * 30000 } else { n };
        }
        if words.first() == Some(&"bestmove") {
            found = words.get(1).and_then(|w| w.parse::<Uci>().ok()?.to_move(p).ok());
            break;
        }
    }
    writeln!(input, "quit").ok();
    child.wait().ok();
    found.map(|m| (m, score))
}
