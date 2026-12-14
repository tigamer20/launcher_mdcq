//! Speed, remaining time and the French progress line ("85.2 Mo / 1.20 Go · 8.4 Mo/s · 2 min 10 s · 120/450 fichiers").
use std::collections::VecDeque;
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub files_done: usize,
    pub files_total: usize,
    pub speed: f64,
    pub eta: Option<f64>,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.bytes_total == 0 { 0.0 } else { (self.bytes_done as f64 / self.bytes_total as f64).min(1.0) as f32 }
    }
}

/// Averages the speed over the last 3 seconds.
pub struct Tracker {
    samples: VecDeque<(Instant, u64)>,
}

impl Default for Tracker {
    fn default() -> Self { Self::new() }
}

impl Tracker {
    pub fn new() -> Self {
        Self { samples: VecDeque::new() }
    }

    pub fn update(&mut self, done: u64, total: u64, files_done: usize, files_total: usize) -> Progress {
        let now = Instant::now();
        self.samples.push_back((now, done));
        while self.samples.len() > 2 && now.duration_since(self.samples[0].0).as_millis() > 3000 {
            self.samples.pop_front();
        }
        let (t0, d0) = self.samples[0];
        let secs = now.duration_since(t0).as_secs_f64();
        let speed = if secs > 0.0 { done.saturating_sub(d0) as f64 / secs } else { 0.0 };
        Progress {
            bytes_done: done,
            bytes_total: total,
            files_done,
            files_total,
            speed,
            eta: if speed > 0.0 { Some(total.saturating_sub(done) as f64 / speed) } else { None },
        }
    }
}

pub fn format_bytes(bytes: f64) -> String {
    const K: f64 = 1024.0;
    if bytes < K {
        format!("{} o", bytes.round())
    } else if bytes < K * K {
        format!("{:.1} Ko", bytes / K)
    } else if bytes < K * K * K {
        format!("{:.1} Mo", bytes / (K * K))
    } else {
        format!("{:.2} Go", bytes / (K * K * K))
    }
}

pub fn format_time(seconds: Option<f64>) -> String {
    match seconds {
        Some(s) if s.is_finite() => {
            if s < 1.0 {
                "moins d'une seconde".into()
            } else if s < 60.0 {
                format!("{} s", s.ceil())
            } else {
                format!("{} min {:02} s", (s / 60.0).floor(), (s % 60.0).ceil() as u64)
            }
        }
        _ => "calcul du temps restant...".into(),
    }
}

pub fn describe(p: &Progress) -> String {
    let mut parts = vec![format!("{} / {}", format_bytes(p.bytes_done as f64), format_bytes(p.bytes_total as f64))];
    if p.speed > 0.0 {
        parts.push(format!("{}/s", format_bytes(p.speed)));
    }
    parts.push(format_time(p.eta));
    if p.files_total > 1 {
        parts.push(format!("{}/{} fichiers", p.files_done, p.files_total));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text() {
        assert_eq!(format_bytes(512.0), "512 o");
        assert_eq!(format_bytes(85.2 * 1024.0 * 1024.0), "85.2 Mo");
        assert_eq!(format_bytes(1.2 * 1024.0 * 1024.0 * 1024.0), "1.20 Go");
        assert_eq!(format_time(Some(130.0)), "2 min 10 s");
        assert_eq!(format_time(Some(0.5)), "moins d'une seconde");
        assert_eq!(format_time(None), "calcul du temps restant...");
        let p = Progress { bytes_done: 1024, bytes_total: 2048, files_done: 1, files_total: 3, speed: 1024.0, eta: Some(1.0) };
        assert_eq!(describe(&p), "1.0 Ko / 2.0 Ko · 1.0 Ko/s · 1 s · 1/3 fichiers");
    }
}
