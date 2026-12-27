//! Звуки синтезируются кодом, файлы не нужны.

use crate::prelude::*;

use rodio::{buffer::SamplesBuffer, Decoder, OutputStream, OutputStreamHandle, Sink};
use std::{fs::File, io::BufReader, path::PathBuf, time::SystemTime};

#[derive(Clone, Copy)]
pub enum Sfx {
    Move,
    Capture,
    Castle,
    Check,
    Mate,
    Wrong,
}

pub struct Player(Option<(OutputStream, OutputStreamHandle)>);

impl Player {
    pub fn new() -> Self {
        Player(OutputStream::try_default().ok())
    }

    pub fn music(&self) -> Music {
        let sink = self.0.as_ref().and_then(|(_, out)| Sink::try_new(out).ok());
        Music {
            sink,
            queue: vec![],
            last: None,
        }
    }

    pub fn play(&self, s: Sfx, volume: f32) {
        let Some((_, out)) = &self.0 else { return };
        const RATE: f32 = 44100.0;
        let mut data = vec![0.0f32; (RATE * 0.9) as usize];
        match s {
            Sfx::Move => knock(&mut data, 0.0, 1.0, 0.8),
            Sfx::Capture => {
                knock(&mut data, 0.0, 1.35, 0.7);
                knock(&mut data, 0.045, 0.9, 1.0);
            }
            Sfx::Castle => {
                knock(&mut data, 0.0, 1.0, 0.8);
                knock(&mut data, 0.14, 0.92, 0.7);
            }
            Sfx::Check => {
                knock(&mut data, 0.0, 1.1, 0.8);
                tone(&mut data, 0.07, 880.0, 0.2, 0.14);
            }
            Sfx::Mate => {
                knock(&mut data, 0.0, 1.0, 1.0);
                tone(&mut data, 0.1, 523.0, 0.25, 0.18);
                tone(&mut data, 0.28, 392.0, 0.5, 0.18);
            }
            Sfx::Wrong => tone(&mut data, 0.0, 150.0, 0.18, 0.25),
        }
        // Усиление с мягким ограничением: на 50% заметно громче прежнего, без хрипа.
        for x in &mut data {
            *x = (*x * volume * 5.0).tanh() * volume.min(0.5) * 2.0;
        }
        out.play_raw(SamplesBuffer::new(1, RATE as u32, data)).ok();
    }
}

/// Стук фигуры по дереву: короткий щелчок плюс быстро гаснущие резонансы доски.
fn knock(data: &mut [f32], start: f32, pitch: f32, volume: f32) {
    // (частота, громкость, время затухания в секундах)
    const MODES: [(f32, f32, f32); 4] = [
        (190.0, 0.35, 0.022),
        (430.0, 0.8, 0.016),
        (1120.0, 0.45, 0.009),
        (2350.0, 0.2, 0.004),
    ];
    let mut seed = 7u32;
    let offset = (start * 44100.0) as usize;
    for (i, out) in data.iter_mut().skip(offset).take(5000).enumerate() {
        let t = i as f32 / 44100.0;
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        let click = ((seed >> 16) as f32 / 32768.0 - 1.0) * (-t / 0.0015).exp() * 0.5;
        let body: f32 = MODES
            .iter()
            .map(|&(f, a, d)| (t * f * pitch * std::f32::consts::TAU).sin() * a * (-t / d).exp())
            .sum();
        *out += (click + body) * volume * 0.4;
    }
}

/// Мягкий сигнал с плавной атакой.
fn tone(data: &mut [f32], start: f32, freq: f32, len: f32, volume: f32) {
    let offset = (start * 44100.0) as usize;
    for (i, out) in data
        .iter_mut()
        .skip(offset)
        .take((len * 44100.0) as usize)
        .enumerate()
    {
        let t = i as f32 / 44100.0;
        let envelope = (t / 0.01).min(1.0) * (-4.0 * t / len).exp();
        *out += (t * freq * std::f32::consts::TAU).sin() * envelope * volume;
    }
}

/// Плейлист из папки music: случайный порядок без повторов, пока не сыграны все файлы.
pub struct Music {
    sink: Option<Sink>,
    queue: Vec<PathBuf>,
    last: Option<PathBuf>,
}

/// Все wav, flac и mp3 из ./music, а если там пусто, из папки music рядом с программой.
fn scan() -> Vec<PathBuf> {
    let near_exe = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.join("music")));
    for dir in [Some(path!("$share$/music")), near_exe]
        .into_iter()
        .flatten()
    {
        let files: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|x| {
                    ["wav", "flac", "mp3"]
                        .iter()
                        .any(|e| x.eq_ignore_ascii_case(e))
                })
            })
            .collect();
        if !files.is_empty() {
            return files;
        }
    }
    vec![]
}

impl Music {
    /// Вызывается раз в секунду: ставит следующий трек, когда предыдущий закончился.
    pub fn tick(&mut self, volume: f32) {
        let Some(sink) = &self.sink else { return };
        sink.set_volume(volume);
        if volume <= 0.0 {
            sink.pause();
            return;
        }
        sink.play();
        if !sink.empty() {
            return;
        }
        if self.queue.is_empty() {
            let mut files = scan();
            let mut seed = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64)
                | 1;
            for i in (1..files.len()).rev() {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                files.swap(i, (seed % (i as u64 + 1)) as usize);
            }
            // Берём с конца: не начинаем новый круг с только что сыгранного.
            if files.len() > 1 && files.last() == self.last.as_ref() {
                files.reverse();
            }
            self.queue = files;
        }
        let Some(path) = self.queue.pop() else { return };
        match File::open(&path)
            .ok()
            .and_then(|f| Decoder::new(BufReader::new(f)).ok())
        {
            Some(track) => sink.append(track),
            None => eprintln!("Не удалось прочитать {}", path.display()),
        }
        self.last = Some(path);
    }
}
