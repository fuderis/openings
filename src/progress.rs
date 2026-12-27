//! Выбор вариантов по навыку игрока. Живёт только в памяти, на диск не пишется.
use std::collections::HashMap;
use std::time::SystemTime;

#[derive(Default)]
pub struct Progress {
    deck: Vec<String>,           // ещё не пройденные в этом круге
    score: HashMap<String, u32>, // ошибки и подсказки по вариантам
    current: Option<String>,     // начатый и не законченный вариант
    last: String,
    seed: u64,
}

impl Progress {
    fn random(&mut self, n: u64) -> u64 {
        if self.seed == 0 {
            self.seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
        }
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed % n
    }

    /// Незаконченный вариант остаётся тем же. Иначе берём следующий из колоды,
    /// но «слабый» вариант может вклиниться вне очереди.
    pub fn next(&mut self, all: &[String]) -> String {
        if let Some(line) = &self.current { return line.clone(); }
        let weak: Vec<(String, u32)> = all.iter().filter(|l| **l != self.last)
            .filter_map(|l| self.score.get(l).map(|&s| (l.clone(), s))).collect();
        let total: u32 = weak.iter().map(|w| w.1).sum();
        // 1 промах: 20% шанс повтора, каждый следующий +5%, потолок 50%.
        let chance = if total == 0 { 0 } else { (15 + 5 * total).min(50) };
        let line = if self.random(100) < chance as u64 {
            let mut ticket = self.random(total as u64) as u32;
            weak.into_iter().find(|w| { if ticket < w.1 { return true; } ticket -= w.1; false }).unwrap().0
        } else {
            if self.deck.is_empty() { self.deck = all.to_vec(); }
            let mut i = self.random(self.deck.len() as u64) as usize;
            // Новый круг не начинаем с только что сыгранного.
            if self.deck[i] == self.last { i = (i + 1) % self.deck.len(); }
            self.deck[i].clone()
        };
        self.current = Some(line.clone());
        line
    }

    pub fn trouble(&mut self) {
        if let Some(line) = &self.current {
            let s = self.score.entry(line.clone()).or_default();
            *s = (*s + 1).min(10);
        }
    }

    /// Ручной выбор из списка.
    pub fn choose(&mut self, line: &str) { self.current = Some(line.to_string()); }

    /// Чистое прохождение вдвое уменьшает «слабость» варианта.
    pub fn finish(&mut self, clean: bool) {
        let Some(line) = self.current.take() else { return };
        self.deck.retain(|l| *l != line);
        if clean {
            if let Some(s) = self.score.get_mut(&line) { *s /= 2; }
            self.score.retain(|_, s| *s > 0);
        }
        self.last = line;
    }

    pub fn done(&self, total: usize) -> usize { total - self.deck.len() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lines() -> Vec<String> { (0..12).map(|i| i.to_string()).collect() }

    #[test]
    fn every_line_once_per_cycle() {
        let (all, mut p) = (lines(), Progress::default());
        for _ in 0..5 {
            let mut seen: Vec<String> = (0..12).map(|_| { let l = p.next(&all); p.finish(true); l }).collect();
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), 12);
        }
    }

    #[test]
    fn weak_line_returns_more_often_without_streaks() {
        let (all, mut p) = (lines(), Progress::default());
        let (mut hits, mut previous) = (0, String::new());
        for _ in 0..600 {
            let l = p.next(&all);
            assert_ne!(l, previous);
            if l == "3" { hits += 1; p.trouble(); }
            p.finish(l != "3");
            previous = l;
        }
        assert!(hits > 100, "{hits}");
    }
}
