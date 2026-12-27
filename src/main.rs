mod config;
mod prelude;

mod engine;

mod explain;
use explain::explain;

mod progress;
use progress::Progress;

mod sound;
use sound::{Player, Sfx};

mod trainer;
use trainer::*;

use prelude::*;
use shakmaty::{san::San, uci::Uci, Chess, Color, File, Move, Position, Rank, Role, Square};
use slint::{ComponentHandle, Model, ModelRc, SharedString, StyledText, Timer, VecModel};
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

slint::include_modules!();

const UI: [[&str; 24]; 2] = [
    [
        "Тренажёр дебютов",
        "Выберите дебют",
        "Настройки",
        "Звук",
        "Музыка",
        "Начать тренировку",
        "В меню",
        "Подсказка",
        "Развернуть доску",
        "Следующий урок",
        "Начать заново",
        "Выход",
        "Все",
        "За белых",
        "За чёрных",
        "Белые",
        "Чёрные",
        "Язык",
        "История ходов",
        "Выбор дебюта",
        "Выбрать вариант",
        "Дальше по уроку",
        "Доиграть с ИИ",
        "Вернуться к игре",
    ],
    [
        "Opening trainer",
        "Choose an opening",
        "Settings",
        "Sound",
        "Music",
        "Start training",
        "Menu",
        "Hint",
        "Flip board",
        "Next lesson",
        "Restart",
        "Exit",
        "All",
        "As White",
        "As Black",
        "White",
        "Black",
        "Language",
        "Move history",
        "Openings",
        "Choose line",
        "Next continuation",
        "Play on vs AI",
        "Back to game",
    ],
];

/// Markdown + accent color for fields and moves (e5, Nf3, e3-e4).
fn rich(text: &str) -> StyledText {
    let mut out = String::new();
    let mut word = String::new();
    for ch in text.chars().chain(Some('\0')) {
        if ch.is_ascii_alphanumeric() || "-–+#=".contains(ch) {
            word.push(ch);
            continue;
        }
        let square = word
            .as_bytes()
            .windows(2)
            .any(|w| (b'a'..=b'h').contains(&w[0]) && (b'1'..=b'8').contains(&w[1]));
        if square {
            out += &format!("<font color=\"#b86e00\">{word}</font>");
        } else {
            out += &word;
        }
        word.clear();
        // one line break in markdown merges lines, so we create paragraphs
        match ch {
            '\0' => {}
            '\n' => out += "\n\n",
            c => out.push(c),
        }
    }
    StyledText::from_markdown(&out).unwrap_or_else(|_| StyledText::from_plain_text(text))
}

/// Divides the overview into blocks with indents: a new one starts with a **header**,
/// bullet points “•” start on a new line, the rest of the line breaks from the file are merged.
fn blocks(intro: &str) -> Vec<StyledText> {
    let mut out: Vec<String> = vec![];
    for line in intro.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match out.last_mut() {
            Some(block) if !line.starts_with("**") => {
                let title =
                    block.starts_with("**") && block.ends_with("**") && !block.ends_with(":**");
                if title {
                    out.push(line.into());
                    continue;
                }
                block.push(if line.starts_with('•') { '\n' } else { ' ' });
                block.push_str(line);
            }
            _ => out.push(line.into()),
        }
    }
    out.iter().map(|b| rich(b)).collect()
}

struct State {
    cfg: StateGuard<Config>,
    user: Color,
    opening: Option<usize>,
    filter: i32,
    previous: i32,
    player: Player,
    tree: Tree,
    names: HashMap<String, String>,
    pos: Chess,
    pieces: Rc<VecModel<Piece>>,
    path: String,
    view: Option<usize>, // history view: how many half‑moves are shown
    lines: Vec<String>,  // continuation of the current lesson
    at: usize,
    ai: bool,
    best: Option<String>, // strongest move in a free game (UCI), when calculated
    variation: String,
    comment: String,
    note: String,
    selected: Option<Square>,
    arrow: String,
    bad: Option<(Square, Square)>,
    error: bool,
    hints: u32,
    hinted: u8, // 0 no, 1 idea, 2 arrow for the current move
    mistakes: u32,
    game: u32,
    progress: HashMap<usize, Progress>,
}

struct Sq {
    file: i32,
    rank: i32,
}

fn sq(s: Square) -> Sq {
    Sq {
        file: u32::from(s.file()) as i32,
        rank: u32::from(s.rank()) as i32,
    }
}

/// Yellow arrow is located at the coordinates of the 8×8 board.
fn arrow(from: Square, to: Square, flipped: bool) -> String {
    let center = |s: Square| {
        let (f, r) = (sq(s).file as f32, sq(s).rank as f32);
        if flipped {
            (7.5 - f, r + 0.5)
        } else {
            (f + 0.5, 7.5 - r)
        }
    };
    let ((x1, y1), (x2, y2)) = (center(from), center(to));
    let len = (x2 - x1).hypot(y2 - y1);
    let (ux, uy) = ((x2 - x1) / len, (y2 - y1) / len);
    let p = |along: f32, side: f32| {
        format!(
            "{} {}",
            x1 + ux * along - uy * side,
            y1 + uy * along + ux * side
        )
    };
    let neck = len - 0.45;
    format!(
        "M {} L {} L {} L {} L {} L {} L {} Z",
        p(0.0, 0.09),
        p(neck, 0.09),
        p(neck, 0.28),
        p(len, 0.0),
        p(neck, -0.28),
        p(neck, -0.09),
        p(0.0, -0.09)
    )
}

/// Position after the first ply moves and the field of the last move.
fn replay(path: &str, ply: usize) -> (Chess, Option<(Square, Square)>) {
    let (mut pos, mut last) = (Chess::default(), None);
    for mv in path.split_whitespace().take(ply) {
        let m = parse(mv, &pos).expect("ошибка в данных");
        // for castling, take the king’s squares (e1g1), not the rooks
        let u = Uci::from_standard(&m).to_string();
        last = u[0..2].parse().ok().zip(u[2..4].parse().ok());
        pos.play_unchecked(&m);
    }
    (pos, last)
}

fn kind(color: Color, role: Role) -> i32 {
    let k = match role {
        Role::King => 0,
        Role::Queen => 1,
        Role::Rook => 2,
        Role::Bishop => 3,
        Role::Knight => 4,
        Role::Pawn => 5,
    };
    k + if color == Color::White { 0 } else { 6 }
}

/// Brings pieces to the position, moving as little as possible.
/// This is how any moves and rewinding are animated.
fn sync(model: &VecModel<Piece>, pos: &Chess) {
    let mut wanted: Vec<(i32, i32, i32)> = pos
        .board()
        .occupied()
        .into_iter()
        .map(|s| {
            let p = pos.board().piece_at(s).unwrap();
            (kind(p.color, p.role), sq(s).file, sq(s).rank)
        })
        .collect();
    let mut free = vec![];
    for i in 0..model.row_count() {
        let p = model.row_data(i).unwrap();
        match wanted
            .iter()
            .position(|&w| p.alive && w == (p.kind, p.file, p.rank))
        {
            Some(k) => {
                wanted.swap_remove(k);
            }
            None => free.push(i),
        }
    }
    // first, transfer the living figures of the same type, and then we return the ones that were removed
    free.sort_by_key(|&i| !model.row_data(i).unwrap().alive);
    for i in free {
        let mut p = model.row_data(i).unwrap();
        match wanted.iter().position(|w| w.0 == p.kind) {
            Some(k) => {
                let w = wanted.swap_remove(k);
                p.file = w.1;
                p.rank = w.2;
                p.alive = true;
            }
            None => p.alive = false,
        }
        model.set_row_data(i, p);
    }
    for w in wanted {
        model.push(Piece {
            kind: w.0,
            file: w.1,
            rank: w.2,
            alive: true,
        });
    }
}

impl State {
    fn tr(&self, ru: &str, en: &str) -> String {
        [ru, en][self.cfg.lang.is_english() as usize].into()
    }

    fn sfx(&self, s: Sfx) {
        let volume = self.cfg.sfx_volume;
        if volume > 0.0 {
            self.player.play(s, volume / 100.0);
        }
    }

    fn ply(&self) -> usize {
        self.path.split_whitespace().count()
    }

    fn line(&self) -> &str {
        self.lines.get(self.at).map_or("", |s| s.as_str())
    }

    fn lesson_list(&self) -> Vec<(String, Vec<String>)> {
        let mut out = vec![];
        lessons(&self.tree, String::new(), &mut out);
        out.sort();
        out
    }

    fn title(&self, path: &str, count: usize) -> String {
        let name = (0..=path.split_whitespace().count()).rev().find_map(|n| {
            self.names.get(
                &path
                    .split_whitespace()
                    .take(n)
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        });
        let moves = if path.is_empty() {
            self.tr("Все продолжения", "All continuations")
        } else {
            numbered(path)
        };
        format!(
            "{moves} ({count}) {}",
            name.map_or("", |n| n.rsplit(": ").next().unwrap_or(n))
        )
    }

    fn progress(&mut self) -> &mut Progress {
        self.progress.entry(self.opening.unwrap_or(0)).or_default()
    }

    /// Forced: a lesson selected manually.
    fn restart(&mut self, forced: Option<usize>) {
        let all = self.lesson_list();
        let ids: Vec<String> = all.iter().map(|l| l.0.clone()).collect();
        if let Some(id) = forced.and_then(|i| ids.get(i)) {
            self.progress().choose(id);
        }
        let id = self.progress().next(&ids);
        self.lines = all.into_iter().find(|l| l.0 == id).map_or(vec![], |l| l.1);
        self.variation = self.title(&id, self.lines.len());
        self.at = 0;
        self.ai = false;
        self.mistakes = 0;
        self.hints = 0;
        self.path.clear();
        self.clear_move();
        self.comment = if self.user == Color::White {
            self.tr("**Вы играете белыми.**", "**You play White.**")
        } else {
            self.tr("**Вы играете чёрными.**", "**You play Black.**")
        };
        self.note = self.tr(
            "Перетащите фигуру или нажмите на неё, затем на поле.",
            "Drag a piece, or click it and then a square.",
        );
    }

    fn clear_move(&mut self) {
        self.pos = replay(&self.path, usize::MAX).0;
        self.view = None;
        self.selected = None;
        self.arrow.clear();
        self.bad = None;
        self.error = false;
        self.hinted = 0;
        self.best = None;
        self.game += 1;
    }

    fn finished(&self) -> bool {
        !self.ai && self.path == self.line()
    }

    /// Next continuation of the same lesson: rewind to the fork.
    fn next_continuation(&mut self) {
        let done = self.line().to_string();
        self.at += 1;
        let common: Vec<String> = self
            .line()
            .split_whitespace()
            .zip(done.split_whitespace())
            .take_while(|(a, b)| a == b)
            .map(|x| x.0.to_string())
            .collect();
        self.path = common.join(" ");
        self.clear_move();
        let fork = common.len();
        let reply = self
            .line()
            .split_whitespace()
            .nth(fork)
            .unwrap_or("")
            .to_string();
        self.comment = format!(
            "**{}** {}",
            self.tr("А если пойдут иначе?", "What if it goes differently?"),
            numbered(&self.path)
        );
        self.note = if self.pos.turn() == self.user {
            String::new()
        } else {
            format!(
                "{} {reply}.",
                self.tr("Теперь соперник выберет", "Now the opponent picks")
            )
        };
    }

    fn advance(&mut self, m: &Move) {
        let san = San::from_move(&self.pos, m).to_string();
        self.pos.play_unchecked(m);
        self.sfx(if self.pos.is_checkmate() {
            Sfx::Mate
        } else if self.pos.is_check() {
            Sfx::Check
        } else if matches!(m, Move::Castle { .. }) {
            Sfx::Castle
        } else if m.is_capture() {
            Sfx::Capture
        } else {
            Sfx::Move
        });
        self.path = join(&self.path, &san);
        self.view = None;
        self.arrow.clear();
        self.hinted = 0;
    }

    /// Comment from the file or based on the type of movement.
    fn idea(&self, mv: &str) -> String {
        let note = self
            .tree
            .get(&join(&self.path, mv))
            .map_or("", |n| n.note.as_str());
        if !note.is_empty() {
            return note.into();
        }
        match parse(mv, &self.pos) {
            Some(Move::Castle { .. }) => {
                self.tr("Уводим короля в безопасность.", "Get the king to safety.")
            }
            Some(m) if m.is_capture() => self.tr(
                "Берём: сохраняем материальный и центральный баланс.",
                "Capture to keep material and the centre.",
            ),
            Some(m) if m.role() == Role::Knight || m.role() == Role::Bishop => self.tr(
                "Развиваем или переводим фигуру на лучшее поле.",
                "Develop or improve a minor piece.",
            ),
            Some(m) if m.role() == Role::Pawn => self.tr(
                "Укрепляем или расширяем пешечный центр.",
                "Support or expand the pawn centre.",
            ),
            _ => self.tr("Улучшаем расположение фигуры.", "Improve the piece."),
        }
    }

    /// Reminder: if the opponent’s pawn attacks our piece.
    fn pawn_warning(&self) -> String {
        let b = self.pos.board();
        for s in b.occupied() {
            let Some(p) = b.piece_at(s) else { continue };
            if p.color != self.user || !matches!(p.role, Role::Knight | Role::Bishop) {
                continue;
            }
            if (b.attacks_to(s, !self.user, b.occupied()) & b.pawns()).any() {
                return format!(
                    "{} {s}. {}",
                    self.tr("Пешка напала на фигуру на", "A pawn attacks your piece on"),
                    self.tr(
                        "Отступите с пользой, разменяйте или ответьте более сильной угрозой.",
                        "Retreat usefully, trade it, or answer with a bigger threat."
                    )
                );
            }
        }
        String::new()
    }

    fn end_text(&mut self) {
        if !self.finished() {
            return;
        }
        let more = self.at + 1 < self.lines.len();
        self.note = format!(
            "{} {}/{}.",
            self.tr("Продолжение пройдено:", "Continuation done:"),
            self.at + 1,
            self.lines.len()
        );
        for (n, ru, en) in [
            (self.mistakes, "Ошибок", "Mistakes"),
            (self.hints, "Подсказок", "Hints"),
        ] {
            if n > 0 {
                self.note += &format!(" {}: {n}.", self.tr(ru, en));
            }
        }
        if !more {
            let clean = self.mistakes == 0 && self.hints == 0;
            let total = self.lesson_list().len();
            let progress = self.progress();
            progress.finish(clean);
            let done = progress.done(total);
            self.note += &format!(
                " {} {done}/{total}.",
                self.tr("Уроков пройдено:", "Lessons covered:")
            );
        }
    }

    fn game_over(&mut self) {
        if self.pos.is_checkmate() {
            self.note = if self.pos.turn() == self.user {
                self.tr("Мат. ИИ выиграл.", "Checkmate. The AI wins.")
            } else {
                self.tr("Мат. Вы выиграли!", "Checkmate. You win!")
            };
        } else if self.pos.is_stalemate()
            || self.pos.is_insufficient_material()
            || self.pos.halfmoves() >= 100
        {
            self.note = self.tr("Ничья.", "Draw.");
        }
    }

    fn over(&self) -> bool {
        self.pos.is_game_over() || self.pos.halfmoves() >= 100
    }

    /// Returns true if the opponent must now make a move.
    fn click(&mut self, to: Square) -> bool {
        self.error = false;
        if self.view.is_some() || self.finished() || self.over() || self.pos.turn() != self.user {
            return false;
        }
        if self
            .pos
            .board()
            .piece_at(to)
            .is_some_and(|p| p.color == self.user)
        {
            self.selected = Some(to);
            return false;
        }
        let Some(from) = self.selected.take() else {
            return false;
        };
        let uci = format!("{from}{to}");
        let found = [uci.clone(), format!("{uci}q")]
            .iter()
            .find_map(|s| s.parse::<Uci>().ok()?.to_move(&self.pos).ok());
        let Some(m) = found else {
            self.note = self.tr("Так эта фигура не ходит.", "That piece cannot move there.");
            return false;
        };
        if self.ai {
            self.best = None;
            self.advance(&m);
            self.note.clear();
            self.game_over();
            return !self.over();
        }
        let san = San::from_move(&self.pos, &m).to_string();
        let Some(node) = self.tree.get(&self.path) else {
            return false;
        };
        let Some(best) = node.next.first().cloned() else {
            return false;
        };
        if san == best {
            let idea = self.idea(&best);
            let facts = explain(&self.pos, &m, &self.cfg.lang);
            self.advance(&m);
            self.comment = format!("✓ **{san}.** {idea}\n{facts}");
            self.note.clear();
            self.end_text();
            !self.finished()
        } else {
            let why = node
                .bad
                .get(&san)
                .cloned()
                .unwrap_or_else(|| critique(&self.pos, &m, &self.cfg.lang));
            self.mistakes += 1;
            self.progress().trouble();
            self.comment = format!(
                "✗ **{san}:** {why}\n{} **{best}**. *{}*",
                self.tr("Лучше", "Better:"),
                self.idea(&best)
            );
            self.note = self.tr("Сделайте другой ход.", "Try another move.");
            self.bad = Some((from, to));
            self.error = true;
            self.sfx(Sfx::Wrong);
            false
        }
    }

    fn hint(&mut self, flipped: bool) {
        if self.view.is_some() || self.finished() || self.over() || self.pos.turn() != self.user {
            return;
        }
        if self.ai {
            return self.ai_hint(flipped);
        }
        let Some(best) = self
            .tree
            .get(&self.path)
            .and_then(|n| n.next.first().cloned())
        else {
            return;
        };
        if self.hinted == 0 {
            self.hinted = 1;
            self.hints += 1;
            self.progress().trouble();
            self.comment = format!("**{}** {}", self.tr("Идея:", "Idea:"), self.idea(&best));
            self.note = self.tr(
                "Нажмите «Подсказка» ещё раз, чтобы увидеть ход.",
                "Press Hint again to see the move.",
            );
        } else if let Some(m) = parse(&best, &self.pos) {
            self.hinted = 2;
            let u = Uci::from_standard(&m).to_string();
            if let (Ok(a), Ok(b)) = (u[0..2].parse::<Square>(), u[2..4].parse::<Square>()) {
                self.arrow = arrow(a, b, flipped);
            }
            self.comment = format!("{} **{best}**", self.tr("Ход:", "Move:"));
            self.note.clear();
        }
    }

    fn ai_hint(&mut self, flipped: bool) {
        let Some(m) = self
            .best
            .as_ref()
            .and_then(|u| u.parse::<Uci>().ok()?.to_move(&self.pos).ok())
        else {
            self.note = self.tr(
                "Ещё считаю, нажмите через секунду.",
                "Still thinking, try again in a second.",
            );
            return;
        };
        let san = San::from_move(&self.pos, &m).to_string();
        if self.hinted == 0 {
            self.hinted = 1;
            self.comment = format!(
                "**{}** {}",
                self.tr("Что даёт сильнейший ход:", "What the strongest move does:"),
                explain(&self.pos, &m, &self.cfg.lang)
            );
            self.note = self.tr(
                "Нажмите «Подсказка» ещё раз, чтобы увидеть ход.",
                "Press Hint again to see the move.",
            );
        } else {
            self.hinted = 2;
            let u = Uci::from_standard(&m).to_string();
            if let (Ok(a), Ok(b)) = (u[0..2].parse::<Square>(), u[2..4].parse::<Square>()) {
                self.arrow = arrow(a, b, flipped);
            }
            self.comment = format!(
                "{} **{san}.** {}",
                self.tr("Сильнейший ход:", "Strongest move:"),
                explain(&self.pos, &m, &self.cfg.lang)
            );
            self.note.clear();
        }
    }

    /// Analysis of your move and the AI’s response.
    /// Before and played: the position and the player’s move.
    fn apply_ai(&mut self, reply: &str, best: &str, loss: i32, before: Option<(Chess, Move)>) {
        let mut text = String::new();
        if let Some((pos, mine)) = before {
            let san = San::from_move(&pos, &mine).to_string();
            let verdict = match loss {
                ..=30 => self.tr("отличный ход", "excellent"),
                31..=90 => self.tr("хороший ход", "good"),
                91..=200 => self.tr("неточность", "inaccuracy"),
                _ => self.tr("серьёзная ошибка", "blunder"),
            };
            text = format!(
                "**{san}:** *{verdict}*. {}",
                explain(&pos, &mine, &self.cfg.lang)
            );
            if loss > 30 {
                if let Some(m) = best.parse::<Uci>().ok().and_then(|u| u.to_move(&pos).ok()) {
                    text += &format!(
                        "\n{} **{}.** {}",
                        self.tr("Сильнее было", "Stronger was"),
                        San::from_move(&pos, &m),
                        explain(&pos, &m, &self.cfg.lang)
                    );
                }
            }
        }
        if let Some(m) = reply
            .parse::<Uci>()
            .ok()
            .and_then(|u| u.to_move(&self.pos).ok())
        {
            let san = San::from_move(&self.pos, &m).to_string();
            text += &format!(
                "\n{} **{san}:** {}",
                self.tr("Соперник", "Opponent"),
                explain(&self.pos, &m, &self.cfg.lang)
            );
            self.advance(&m);
        }
        if !text.is_empty() {
            self.comment = text.trim().to_string();
        }
        self.note = self.pawn_warning();
        self.game_over();
    }

    fn reply(&mut self) {
        let Some(mv) = self
            .line()
            .split_whitespace()
            .nth(self.ply())
            .map(String::from)
        else {
            return;
        };
        let Some(m) = parse(&mv, &self.pos) else {
            return;
        };
        let facts = explain(&self.pos, &m, &self.cfg.lang);
        self.advance(&m);
        self.comment += &format!("\n{} **{mv}:** {facts}", self.tr("Соперник", "Opponent"));
        self.note = format!(
            "{} {mv}. {}",
            self.tr("Соперник ответил", "Opponent played"),
            self.pawn_warning()
        );
        self.end_text();
    }

    fn go(&mut self, ply: i32) {
        let ply = ply.clamp(0, self.ply() as i32) as usize;
        self.view = (ply < self.ply()).then_some(ply);
        self.selected = None;
        self.sfx(Sfx::Move);
    }
}

fn show(app: &App, s: &State) {
    let ply = s.view.unwrap_or(s.ply());
    let (pos, last) = replay(&s.path, ply);
    sync(&s.pieces, &pos);
    let live = s.view.is_none();
    let index = |x: Option<Square>| x.map_or(-1, |x| u32::from(x) as i32);
    app.set_selected(index(s.selected));
    // only legal moves: pins and squares under threat for the king have already been taken into account
    let targets: Vec<Target> = s.selected.filter(|_| live).map_or(vec![], |from| {
        s.pos
            .legal_moves()
            .iter()
            .filter(|m| m.from() == Some(from))
            .filter_map(|m| {
                let u = Uci::from_standard(m).to_string();
                let to: Square = u.get(2..4)?.parse().ok()?;
                Some(Target {
                    file: sq(to).file,
                    rank: sq(to).rank,
                    capture: m.is_capture(),
                })
            })
            .collect()
    });
    app.set_targets(ModelRc::new(VecModel::from(targets)));
    app.set_arrow(if live { s.arrow.as_str() } else { "" }.into());
    app.set_bad_from(index(s.bad.map(|b| b.0)));
    app.set_bad_to(index(s.bad.map(|b| b.1)));
    app.set_last_from(index(last.map(|l| l.0)));
    app.set_last_to(index(last.map(|l| l.1)));
    app.set_error(s.error && live);
    app.set_variation(s.variation.as_str().into());
    let moves: Vec<&str> = s.path.split_whitespace().collect();
    let rows: Vec<Row> = moves
        .chunks(2)
        .enumerate()
        .map(|(n, pair)| Row {
            number: format!("{}.", n + 1).into(),
            white: pair[0].into(),
            black: pair.get(1).copied().unwrap_or("").into(),
        })
        .collect();
    app.set_can_return(s.opening.is_some() && s.previous != 0);
    app.set_history(ModelRc::new(VecModel::from(rows)));
    app.set_ply(ply as i32);
    app.set_total(moves.len() as i32);
    let name = s.opening.map_or("", |i| {
        OPENINGS[i]
            .0
            .split('|')
            .nth(s.cfg.lang.is_english() as usize)
            .unwrap_or("")
    });
    app.set_heading(
        format!(
            "{} {} • {}",
            s.tr("Ход", "Move"),
            ply / 2 + 1,
            name.split(" (").next().unwrap_or(name)
        )
        .into(),
    );
    app.set_black(s.user == Color::Black);
    app.set_comment(rich(&s.comment));
    app.set_note(s.note.as_str().into());
    app.set_finished(s.finished());
    app.set_ai(s.ai);
    app.set_more(s.at + 1 < s.lines.len());
}

/// AI and parsing work in a separate thread so that the window doesn’t freeze.
fn schedule_ai(app: &App, s: &State) {
    let (weak, pos, game, path) = (app.as_weak(), s.pos.clone(), s.game, s.path.clone());
    std::thread::spawn(move || {
        // analyze the player’s last move, if there was one
        let ply = path.split_whitespace().count();
        let (mut best, mut loss) = (String::new(), 0);
        if ply > 0 {
            let before = replay(&path, ply - 1).0;
            if let Some((m, score)) = engine::analyse(&before) {
                let now = engine::analyse(&pos).map_or(0, |x| -x.1);
                loss = (score - now).max(0);
                if path.split_whitespace().last() == Some(&San::from_move(&before, &m).to_string())
                {
                    loss = 0;
                }
                best = Uci::from_standard(&m).to_string();
            }
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        let reply = engine::best_move(&pos, seed)
            .map(|m| Uci::from_standard(&m).to_string())
            .unwrap_or_default();
        weak.upgrade_in_event_loop(move |a| {
            a.invoke_engine_done(reply.into(), best.into(), loss, game as i32)
        })
        .ok();
    });
}

/// Calculate the strongest move in advance for the “Hint” button.
fn prepare_hint(app: &App, s: &State) {
    if !s.ai || s.over() || s.pos.turn() != s.user {
        return;
    }
    let (weak, pos, game) = (app.as_weak(), s.pos.clone(), s.game);
    std::thread::spawn(move || {
        if let Some((m, _)) = engine::analyse(&pos) {
            let uci = Uci::from_standard(&m).to_string();
            weak.upgrade_in_event_loop(move |a| a.invoke_hint_ready(uci.into(), game as i32))
                .ok();
        }
    });
}

/// It shows the position and, if it’s the opponent’s move, initiates it.
fn start(app: &App, state: &Rc<RefCell<State>>) {
    show(app, &state.borrow());
    prepare_hint(app, &state.borrow());
    let (theirs, ai) = {
        let s = state.borrow();
        (s.pos.turn() != s.user && !s.finished() && !s.over(), s.ai)
    };
    if theirs {
        if ai {
            schedule_ai(app, &state.borrow());
        } else {
            schedule_reply(app, state);
        }
    }
}

fn schedule_reply(app: &App, state: &Rc<RefCell<State>>) {
    let (weak, state, game) = (app.as_weak(), state.clone(), state.borrow().game);
    Timer::single_shot(Duration::from_millis(700), move || {
        if state.borrow().game != game {
            return;
        }
        state.borrow_mut().reply();
        if let Some(a) = weak.upgrade() {
            show(&a, &state.borrow());
        }
    });
}

fn labels(app: &App, lang: usize, filter: i32) {
    app.set_lang(lang as i32);
    app.set_filter(filter);
    app.set_t(ModelRc::new(VecModel::from(
        UI[lang]
            .iter()
            .map(|&x| x.into())
            .collect::<Vec<SharedString>>(),
    )));
    let list: Vec<Opening> = OPENINGS
        .iter()
        .enumerate()
        .filter(|(_, o)| filter == 0 || o.2 == (filter == 2))
        .map(|(id, o)| {
            let name = o.0.split('|').nth(lang).unwrap_or(o.0);
            Opening {
                name: name.split(" (").next().unwrap_or(name).into(),
                black: o.2,
                id: id as i32,
            }
        })
        .collect();
    app.set_openings(ModelRc::new(VecModel::from(list)));
}

#[tokio::main]
async fn main() -> Result<()> {
    Config::init(path!("$config$/config.toml")).await?;
    Logger::init(path!("$state$/logs"), 1000).await?;

    let app = App::new()?;
    let lang = usize::from(Config::get().lang.is_english());

    let state = Rc::new(RefCell::new(State {
        cfg: Config::lock().await,
        user: Color::White,
        opening: None,
        filter: 0,
        previous: 0,
        player: Player::new(),
        tree: Tree::new(),
        names: HashMap::new(),
        pos: Chess::default(),
        pieces: Rc::new(VecModel::default()),
        path: String::new(),
        view: None,
        lines: vec![],
        at: 0,
        ai: false,
        best: None,
        variation: String::new(),
        comment: String::new(),
        note: String::new(),
        selected: None,
        arrow: String::new(),
        bad: None,
        error: false,
        hints: 0,
        hinted: 0,
        mistakes: 0,
        game: 0,
        progress: HashMap::new(),
    }));
    labels(&app, lang, 0);
    app.set_sfx_volume(Config::get().sfx_volume);
    app.set_music_volume(Config::get().music_volume);
    app.set_pieces(ModelRc::from(state.borrow().pieces.clone()));

    macro_rules! on {
        ($setter:ident, |$a:ident, $s:ident $(, $arg:ident)*| $body:block) => {{
            let (weak, state) = (app.as_weak(), state.clone());
            app.$setter(move |$($arg),*| {
                let $a = weak.unwrap();
                let $s = &state;
                $body
            });
        }};
    }

    on!(on_language, |a, s, i| {
        let mut st = s.borrow_mut();
        st.cfg.lang = if i == 1 { Lang::English } else { Lang::Russian };
        st.cfg.sync();
        st.cfg.blocking_save().ok();

        if let Some(i) = st.opening {
            st.tree = load(OPENINGS[i].1, st.cfg.lang.is_english() as usize).1;
        }
        labels(&a, st.cfg.lang.is_english() as usize, st.filter);
    });
    let player = Rc::new(RefCell::new(state.borrow().player.music()));
    player
        .borrow_mut()
        .tick(state.borrow().cfg.music_volume / 100.0);
    let ticker = Timer::default();
    let (p, s) = (player.clone(), state.clone());
    ticker.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(1),
        move || {
            p.borrow_mut().tick(s.borrow().cfg.music_volume / 100.0);
        },
    );
    let p = player.clone();
    on!(on_volume_changed, |a, s| {
        let mut st = s.borrow_mut();
        st.cfg.sfx_volume = a.get_sfx_volume();
        st.cfg.music_volume = a.get_music_volume();
        st.cfg.sync();
        st.cfg.blocking_save().ok();

        p.borrow_mut().tick(st.cfg.music_volume / 100.0);
    });
    on!(on_sfx_released, |_a, s| {
        s.borrow().sfx(Sfx::Move);
    });
    app.on_quit(|| {
        slint::quit_event_loop().ok();
    });
    on!(on_choose, |a, s, i| {
        let o = OPENINGS[i as usize];
        let mut st = s.borrow_mut();
        let (intro, tree) = load(o.1, st.cfg.lang.is_english() as usize);
        st.tree = tree;
        st.opening = Some(i as usize);
        st.previous = 0;
        a.set_can_return(false);
        st.game += 1;
        st.names = names(include_str!("../data/openings.pgn"));
        st.user = if o.2 { Color::Black } else { Color::White };
        a.set_flipped(o.2);
        a.set_intro(ModelRc::new(VecModel::from(blocks(&intro))));
        a.set_screen(1);
    });
    on!(on_begin, |a, s| {
        s.borrow_mut().restart(None);
        a.set_screen(2);
        start(&a, s);
    });
    // button at the bottom: continue with the lesson, go to the next lesson, or start the current one over
    on!(on_again, |a, s| {
        {
            let mut st = s.borrow_mut();
            if st.finished() && st.at + 1 < st.lines.len() {
                st.next_continuation();
            } else {
                st.restart(None);
            }
        }
        start(&a, s);
    });
    on!(on_open_list, |a, s| {
        let st = s.borrow();
        let list: Vec<SharedString> = st
            .lesson_list()
            .iter()
            .map(|l| st.title(&l.0, l.1.len()).into())
            .collect();
        a.set_lessons(ModelRc::new(VecModel::from(list)));
    });
    on!(on_pick, |a, s, i| {
        s.borrow_mut().restart(Some(i as usize));
        start(&a, s);
    });
    on!(on_play_ai, |a, s| {
        {
            let mut st = s.borrow_mut();
            // if lesson hasn’t been completed yet, count what has been covered
            if st.at + 1 < st.lines.len() {
                let clean = st.mistakes + st.hints == 0;
                st.progress().finish(clean);
            }
            st.ai = true;
            st.clear_move();
            st.comment = st.tr(
                "**Свободная игра с ИИ.** Реализуйте преимущество дебюта.",
                "**Free play against the AI.** Use your opening advantage.",
            );
            st.note.clear();
        }
        start(&a, s);
    });
    on!(on_engine_done, |a, s, reply, best, loss, game| {
        {
            let mut st = s.borrow_mut();
            if st.game != game as u32 || !st.ai {
                return;
            }
            // if position is still with the opponent and moves have already been made, the last move was made by the player
            let ply = st.ply();
            let before = if ply == 0 {
                None
            } else {
                let pos = replay(&st.path, ply - 1).0;
                let last = st
                    .path
                    .split_whitespace()
                    .last()
                    .and_then(|mv| parse(mv, &pos));
                last.filter(|_| pos.turn() == st.user).map(|m| (pos, m))
            };
            st.apply_ai(&reply, &best, loss, before);
        }
        show(&a, &s.borrow());
        prepare_hint(&a, &s.borrow());
    });
    on!(on_hint_ready, |a, s, uci, game| {
        let mut st = s.borrow_mut();
        if st.game == game as u32 && a.get_screen() >= 0 {
            st.best = Some(uci.into());
        }
    });
    on!(on_go, |a, s, ply| {
        s.borrow_mut().go(ply);
        show(&a, &s.borrow());
    });
    // game in the menu is not reset: Esc returns you to it
    on!(on_menu, |a, s| {
        s.borrow_mut().previous = a.get_screen();
        a.set_can_return(true);
        a.set_screen(0);
    });
    on!(on_escape_pressed, |a, s| {
        if a.get_screen() == 0 {
            a.set_screen(s.borrow().previous);
            if a.get_screen() == 2 {
                show(&a, &s.borrow());
            }
        } else {
            s.borrow_mut().previous = a.get_screen();
            a.set_can_return(true);
            a.set_screen(0);
        }
    });
    on!(on_filtered, |a, s, i| {
        let mut st = s.borrow_mut();
        st.filter = i;
        labels(&a, st.cfg.lang.is_english() as usize, i);
    });
    on!(on_hint, |a, s| {
        s.borrow_mut().hint(a.get_flipped());
        show(&a, &s.borrow());
    });
    on!(on_flip, |a, s| {
        a.set_flipped(!a.get_flipped());
        let mut st = s.borrow_mut();
        if !st.arrow.is_empty() {
            st.hint(a.get_flipped());
        }
        show(&a, &st);
    });
    on!(on_press, |a, s, file, rank| {
        let target = Square::from_coords(File::new(file as u32), Rank::new(rank as u32));
        let opponent = s.borrow_mut().click(target);
        show(&a, &s.borrow());
        if opponent {
            if s.borrow().ai {
                schedule_ai(&a, &s.borrow());
            } else {
                schedule_reply(&a, s);
            }
        }
    });
    app.run()?;

    Ok(())
}

#[cfg(test)]
mod rich_tests {
    use super::*;
    #[test]
    fn markdown_is_accepted() {
        for o in OPENINGS {
            for lang in 0..2 {
                let (intro, tree) = load(o.1, lang);
                let notes = tree
                    .values()
                    .flat_map(|n| n.bad.values().chain(Some(&n.note)));
                for text in notes.chain(Some(&intro)) {
                    // if the parsing failed, rich() would return the tags as plain text
                    assert!(
                        rich(text) != StyledText::from_plain_text(text)
                            || !text.contains(['*', '4', '5']),
                        "{text}"
                    );
                }
            }
        }
        assert!(
            StyledText::from_markdown("**a** <font color=\"#b86e00\">e5</font>\n\n• b").is_ok()
        );
    }
}

#[cfg(test)]
mod lesson_tests {
    use super::*;
    #[test]
    fn lessons_cover_all_lines_and_engine_replies() {
        for o in OPENINGS {
            let (_, tree) = load(o.1, 0);
            let mut out = vec![];
            lessons(&tree, String::new(), &mut out);
            let covered: usize = out.iter().map(|l| l.1.len()).sum();
            assert_eq!(covered, all_lines_from(&tree, "").len());
            println!("{}: вариантов {covered}, уроков {}", o.0, out.len());
        }
        let started = std::time::Instant::now();
        let (pos, _) = replay("e4 e5 Nf3 Nc6 Bc4 Bc5", 6);
        assert!(engine::best_move(&pos, 1).is_some());
        println!("ход ИИ: {:?}", started.elapsed());
    }
}
