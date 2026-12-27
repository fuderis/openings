use crate::prelude::*;

use shakmaty::{san::San, uci::Uci, Chess, File, Move, Position, Role};
use std::collections::HashMap;

/// Новый дебют = два файла в data/ и одна строка здесь.
/// (название ru|en, данные, играем ли за чёрных)
pub const OPENINGS: &[(&str, &str, bool)] = &[
    (
        "Дебют Берда (белые)|Bird's Opening (White)",
        concat!(
            include_str!("../data/bird.txt"),
            include_str!("../data/from.txt")
        ),
        false,
    ),
    (
        "Итальянская партия (белые)|Italian Game (White)",
        include_str!("../data/italian.txt"),
        false,
    ),
    (
        "Испанская партия (белые)|Ruy Lopez (White)",
        include_str!("../data/ruy.txt"),
        false,
    ),
    (
        "Королевский гамбит (белые)|King's Gambit (White)",
        include_str!("../data/kings.txt"),
        false,
    ),
    (
        "Ферзевый гамбит (белые)|Queen's Gambit (White)",
        include_str!("../data/queens.txt"),
        false,
    ),
    (
        "Сицилианская защита (чёрные)|Sicilian Defence (Black)",
        include_str!("../data/sicilian.txt"),
        true,
    ),
    (
        "Французская защита (чёрные)|French Defence (Black)",
        include_str!("../data/french.txt"),
        true,
    ),
    (
        "Защита Пирца–Уфимцева (чёрные)|Pirc Defence (Black)",
        include_str!("../data/pirc.txt"),
        true,
    ),
    (
        "Защита Каро–Канн (чёрные)|Caro-Kann Defence (Black)",
        include_str!("../data/caro.txt"),
        true,
    ),
];

#[derive(Default)]
pub struct Node {
    pub next: Vec<String>,
    pub note: String,
    pub bad: HashMap<String, String>,
}
pub type Tree = HashMap<String, Node>;

pub fn load(text: &str, lang: usize) -> (String, Tree) {
    let (mut intro, mut tree) = (String::new(), Tree::new());
    for line in text.lines() {
        if let Some(t) = line.strip_prefix('>') {
            if let Some(t) = t.strip_prefix(["ru", "en"][lang]) {
                intro += t.trim_start();
                intro.push('\n');
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some(moves) = line.strip_prefix("+ ") {
            let mut path = String::new();
            for mv in moves.split_whitespace() {
                let node = tree.entry(path.clone()).or_default();
                if !node.next.iter().any(|m| m == mv) {
                    node.next.push(mv.to_string());
                }
                path = join(&path, mv);
            }
            tree.entry(path).or_default();
            continue;
        }
        let Some((left, both)) = line.split_once(" = ") else {
            continue;
        };
        let Some((ru, en)) = both.split_once(" | ") else {
            continue;
        };
        let note = [ru, en][lang];
        if let Some((path, bad)) = left.split_once('!') {
            let node = tree.entry(path.trim().to_string()).or_default();
            node.bad.insert(bad.trim().to_string(), note.to_string());
        } else {
            let mut path = String::new();
            for mv in left.split_whitespace() {
                let node = tree.entry(path.clone()).or_default();
                if !node.next.iter().any(|m| m == mv) {
                    node.next.push(mv.to_string());
                }
                path = join(&path, mv);
            }
            tree.entry(path).or_default().note = note.to_string();
        }
    }
    (intro, tree)
}

/// Все варианты дебюта: пути от начала до конца ветки.
pub fn all_lines_from(tree: &Tree, start: &str) -> Vec<String> {
    let (mut out, mut stack) = (vec![], vec![start.to_string()]);
    while let Some(path) = stack.pop() {
        match tree.get(&path).filter(|n| !n.next.is_empty()) {
            Some(node) => stack.extend(node.next.iter().map(|m| join(&path, m))),
            None => out.push(path),
        }
    }
    out
}

pub fn join(path: &str, mv: &str) -> String {
    if path.is_empty() {
        mv.to_string()
    } else {
        format!("{path} {mv}")
    }
}

pub fn names(pgn: &str) -> HashMap<String, String> {
    let (mut map, mut name) = (HashMap::new(), "");
    for line in pgn.lines() {
        if let Some(rest) = line.strip_prefix("[Event \"") {
            name = rest.trim_end_matches("\"]");
        } else if line.starts_with("1.") {
            let moves: Vec<&str> = line
                .split_whitespace()
                .filter(|t| !t.contains('.') && *t != "*")
                .collect();
            map.insert(moves.join(" "), name.to_string());
        }
    }
    map
}

pub fn parse(input: &str, pos: &Chess) -> Option<Move> {
    let s = input.replace('0', "O");
    if let Ok(san) = s.parse::<San>() {
        if let Ok(m) = san.to_move(pos) {
            return Some(m);
        }
    }
    input.parse::<Uci>().ok()?.to_move(pos).ok()
}

/// Комментарий к ходу, которого нет в репертуаре.
pub fn critique(pos: &Chess, m: &Move, lang: &Lang) -> String {
    let lang = lang.is_english() as usize;
    let tr = |ru: &str, en: &str| [ru, en][lang].to_string();
    let mut after = pos.clone();
    after.play_unchecked(m);
    let replies = after.legal_moves();
    for r in &replies {
        let mut p = after.clone();
        p.play_unchecked(r);
        if p.is_checkmate() {
            return format!(
                "{} {}.",
                tr(
                    "**Зевок:** соперник ставит мат ходом",
                    "**Blunder:** the opponent mates with"
                ),
                San::from_move(&after, r)
            );
        }
    }
    if replies.iter().any(|r| r.to() == m.to() && r.is_capture()) {
        return tr(
            "Фигуру на этом поле можно взять. Проверьте, окупается ли размен.",
            "The piece can be captured there. Check that the trade pays off.",
        );
    }
    let why = match m.role() {
        Role::Queen => "Ранний выход ферзя даёт сопернику темпы для развития.|An early queen move gives the opponent tempi.",
        Role::King => "Король теряет право на рокировку или тратит темп.|The king loses castling rights or wastes a tempo.",
        Role::Knight if matches!(m.to().file(), File::A | File::H) => "Конь на краю доски контролирует мало полей.|A knight on the rim controls few squares.",
        Role::Pawn if matches!(m.to().file(), File::G | File::H) => "Пешки g и h без нужды ослабляют фланг.|Needless g and h pawn moves weaken the flank.",
        _ => "Ход не обязательно проигрывает, но он вне плана дебюта.|Not necessarily losing, but outside the opening plan.",
    };
    let (ru, en) = why.split_once('|').unwrap_or((why, why));
    tr(ru, en)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::Color;

    #[test]
    fn all_moves_are_legal() {
        for o in OPENINGS {
            let (_, tree) = load(o.1, 0);
            assert_eq!(tree.len(), load(o.1, 1).1.len());
            for (path, node) in &tree {
                let mut pos = Chess::default();
                for mv in path.split_whitespace() {
                    let m = parse(mv, &pos).unwrap_or_else(|| panic!("{path}: {mv}"));
                    pos.play_unchecked(&m);
                }
                for mv in node.next.iter().chain(node.bad.keys()) {
                    assert!(parse(mv, &pos).is_some(), "{path}: {mv}");
                }
                let user = if o.2 { Color::Black } else { Color::White };
                if pos.turn() == user {
                    assert!(node.next.len() <= 1, "два ответа: {path}");
                }
            }
        }
    }
}

/// Похожие варианты объединяются: ветка, где не больше 5 концовок, это один урок.
pub fn lessons(tree: &Tree, path: String, out: &mut Vec<(String, Vec<String>)>) {
    let mut ends = all_lines_from(tree, &path);
    match tree.get(&path) {
        Some(node) if ends.len() > 5 => {
            for m in &node.next {
                lessons(tree, join(&path, m), out);
            }
        }
        _ => {
            ends.sort();
            out.push((path, ends));
        }
    }
}

/// «f4 e5 fxe5» -> «1.f4 e5 2.fxe5»
pub fn numbered(path: &str) -> String {
    path.split_whitespace()
        .enumerate()
        .map(|(i, m)| {
            if i % 2 == 0 {
                format!("{}.{m}", i / 2 + 1)
            } else {
                m.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
