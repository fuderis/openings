//! Объяснение хода по позиции: что он берёт, защищает, атакует, открывает и что оставляет под боем.

use crate::prelude::*;

use shakmaty::{Bitboard, Chess, Move, Position, Role, Square};

fn value(r: Role) -> u32 {
    match r {
        Role::Pawn => 1,
        Role::Knight | Role::Bishop => 3,
        Role::Rook => 5,
        Role::Queen => 9,
        Role::King => 100,
    }
}

fn name(r: Role, lang: usize) -> &'static str {
    // В русском все названия стоят в винительном падеже: «берёт ферзя», «защищает пешку».
    let (ru, en) = match r {
        Role::Pawn => ("пешку", "pawn"),
        Role::Knight => ("коня", "knight"),
        Role::Bishop => ("слона", "bishop"),
        Role::Rook => ("ладью", "rook"),
        Role::Queen => ("ферзя", "queen"),
        Role::King => ("короля", "king"),
    };
    [ru, en][lang]
}

fn attacked(p: &Chess, s: Square, by: shakmaty::Color) -> Bitboard {
    p.board().attacks_to(s, by, p.board().occupied())
}

/// Под боем: не защищена или нападает более дешёвая фигура.
fn hanging(p: &Chess, s: Square) -> bool {
    let Some(piece) = p.board().piece_at(s) else {
        return false;
    };
    let enemies = attacked(p, s, !piece.color);
    piece.role != Role::King
        && enemies.any()
        && (attacked(p, s, piece.color).is_empty()
            || enemies
                .into_iter()
                .any(|e| value(p.board().role_at(e).unwrap()) < value(piece.role)))
}

pub fn explain(before: &Chess, m: &Move, lang: &Lang) -> String {
    let lang = lang.is_english() as usize;

    let t = |ru: &str, en: &str| [ru, en][lang].to_string();
    let us = before.turn();
    let mut after = before.clone();
    after.play_unchecked(m);
    let board = after.board();
    let mut facts: Vec<String> = vec![];
    let to = match m {
        Move::Castle { king, rook } => {
            facts.push(t(
                "рокировка уводит короля из центра и вводит ладью в игру",
                "castling tucks the king away and activates the rook",
            ));
            let file = if rook.file() > king.file() {
                shakmaty::File::F
            } else {
                shakmaty::File::D
            };
            Square::from_coords(file, king.rank())
        }
        _ => m.to(),
    };
    let role = board.role_at(to).unwrap_or(m.role());
    if after.is_checkmate() {
        return t("Мат.", "Checkmate.");
    }
    if after.is_check() {
        facts.push(t("объявляет шах", "gives check"));
    }
    if let Some(c) = m.capture() {
        let trade = if attacked(&after, to, !us).is_empty() {
            t("которую нечем отбить", "and it cannot be recaptured")
        } else if value(c) > value(role) {
            t(
                "выгодный размен даже с ответным взятием",
                "a good trade even after recapture",
            )
        } else {
            t(
                "соперник может отбить на этом поле",
                "the opponent can recapture",
            )
        };
        facts.push(format!(
            "{} {} {} {to} ({trade})",
            t("берёт", "takes the"),
            name(c, lang),
            t("на", "on")
        ));
    }
    let home = if us.is_white() {
        shakmaty::Rank::First
    } else {
        shakmaty::Rank::Eighth
    };
    if let Some(from) = m.from() {
        if matches!(role, Role::Knight | Role::Bishop) && from.rank() == home {
            facts.push(t("развивает фигуру", "develops a piece"));
        }
        if attacked(before, from, !us).any() && !hanging(&after, to) && m.capture().is_none() {
            facts.push(t("уходит из-под нападения", "steps out of attack"));
        }
    }
    let centre = [Square::D4, Square::E4, Square::D5, Square::E5];
    if role == Role::Pawn && centre.contains(&to) {
        facts.push(t("занимает центр", "occupies the centre"));
    } else if role != Role::King {
        let seen: Vec<String> = centre
            .iter()
            .filter(|&&s| board.attacks_from(to).contains(s))
            .map(|s| s.to_string())
            .collect();
        if !seen.is_empty() {
            facts.push(format!(
                "{} {}",
                t(
                    "контролирует центральные поля",
                    "controls the central squares"
                ),
                seen.join(", ")
            ));
        }
    }
    for s in board.attacks_from(to) {
        let Some(piece) = board.piece_at(s) else {
            continue;
        };
        if piece.color != us && piece.role != Role::King && hanging(&after, s) {
            facts.push(format!(
                "{} {} {} {s}",
                t("нападает на", "attacks the"),
                name(piece.role, lang),
                t("на", "on")
            ));
        } else if piece.color == us
            && piece.role != Role::King
            && attacked(before, s, !us).any()
            && !attacked(before, s, us).contains(m.from().unwrap_or(to))
        {
            facts.push(format!(
                "{} {} {} {s}, {}",
                t("защищает", "defends the"),
                name(piece.role, lang),
                t("на", "on"),
                t("на которую нападает соперник", "which is under attack")
            ));
        }
    }
    // Открытые линии для своих дальнобойных фигур.
    for s in board.by_color(us) & (board.bishops() | board.queens()) {
        if s != to && board.attacks_from(s).count() >= before.board().attacks_from(s).count() + 3 {
            let r = board.role_at(s).unwrap();
            facts.push(format!(
                "{} {} {} {s}",
                t("открывает дорогу: теперь свободнее", "opens lines for the"),
                name(r, lang),
                t("на", "on")
            ));
        }
    }
    // Если сказать почти нечего, объясняем пространство и новые поля под контролем.
    if facts.len() < 2 {
        let advance = if us.is_white() {
            u32::from(to.rank())
        } else {
            7 - u32::from(to.rank())
        };
        if role == Role::Pawn && advance >= 3 {
            facts.push(t(
                "захватывает пространство и ограничивает фигуры соперника",
                "gains space and restricts the opponent’s pieces",
            ));
        }
        let old = m
            .from()
            .map_or(Bitboard::EMPTY, |f| before.board().attacks_from(f));
        let new: Vec<String> = board
            .attacks_from(to)
            .into_iter()
            .filter(|&s| !old.contains(s) && board.piece_at(s).is_none())
            .take(4)
            .map(|s| s.to_string())
            .collect();
        if !new.is_empty() && role != Role::King {
            facts.push(format!(
                "{} {}",
                t("берёт под контроль поля", "takes control of"),
                new.join(", ")
            ));
        }
    }
    let mut out = if facts.is_empty() {
        t(
            "Тихий ход: улучшает расположение фигур.",
            "A quiet move that improves the position.",
        )
    } else {
        format!("{}.", capitalize(&facts.join("; ")))
    };
    let loose: Vec<String> = (board.by_color(us))
        .into_iter()
        .filter(|&s| hanging(&after, s))
        .map(|s| {
            format!(
                "{} {} {s}",
                name(board.role_at(s).unwrap(), lang),
                t("на", "on")
            )
        })
        .collect();
    if !loose.is_empty() {
        out += &format!(
            " {} {}.",
            t(
                "Следите: соперник может выиграть",
                "Watch out, the opponent can win the"
            ),
            loose.join(", ")
        );
    }
    out
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| {
        f.to_uppercase().collect::<String>() + c.as_str()
    })
}
