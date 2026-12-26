//! On-demand diagnostics. Only the process detail page enumerates PIDs.
mod sample;
pub(crate) use sample::Capacity;
pub use sample::Snapshot;
use std::{
    thread,
    time::{Duration, Instant},
};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    #[default]
    Cpu,
    Memory,
}

pub(crate) struct Process {
    pub name: String,
    pub cpu: Option<f32>,
    pub mib: f32,
}

type Reader = fn(bool) -> Option<Snapshot>;

struct Query {
    processes: bool,
    job: thread::JoinHandle<Option<Snapshot>>,
}

pub(crate) struct Resources {
    reader: Option<Reader>,
    pending: Option<Query>,
    process_reply: bool,
    last: Option<Instant>,
    previous: Snapshot,
    steps: usize,
    pub history: [Option<u8>; 60],
    pub cores: [Option<u8>; 4],
    pub processes: Vec<Process>,
    pub sort: Sort,
}

impl Default for Resources {
    fn default() -> Self {
        // Reproducible offline preview, independent of the host and its apps.
        let mut demo = Self::new(None);
        demo.history = [
            11, 13, 16, 15, 12, 10, 12, 12, 17, 22, 18, 32, 55, 72, 61, 40, 30, 27, 19, 17, 16, 13,
            16, 18, 23, 20, 19, 18, 19, 24, 32, 42, 37, 44, 68, 72, 52, 32, 30, 26, 22, 19, 20, 21,
            24, 20, 22, 30, 37, 33, 21, 23, 29, 25, 22, 18, 17, 20, 22, 24,
        ]
        .map(Some);
        demo.cores = [38, 18, 27, 13].map(Some);
        demo.previous.memory = Some(Capacity {
            free: 84 * 1024,
            total: 220 * 1024,
            available: true,
        });
        demo.previous.disk = Some(Capacity {
            free: 21 * 1024,
            total: 112 * 1024,
            available: false,
        });
        demo.processes = [
            ("air-display", 15.8, 34.2),
            ("air-service", 4.2, 12.6),
            ("wpa_supplicant", 1.8, 3.8),
            ("adbd", 1.3, 4.7),
            ("udhcpc", 0.6, 1.1),
            ("init", 0.3, 1.4),
        ]
        .into_iter()
        .map(|(name, cpu, mib)| Process {
            name: name.into(),
            cpu: Some(cpu),
            mib,
        })
        .collect();
        demo
    }
}

impl Resources {
    pub fn live(reader: Reader) -> Self {
        Self::new(Some(reader))
    }

    fn new(reader: Option<Reader>) -> Self {
        Self {
            reader,
            steps: 1,
            pending: None,
            process_reply: false,
            last: None,
            previous: Snapshot::default(),
            history: [None; 60],
            cores: [None; 4],
            processes: Vec::new(),
            sort: Sort::Cpu,
        }
    }

    pub fn loading_processes(&self) -> bool {
        self.reader.is_some() && !self.process_reply
    }

    pub fn cpu(&self) -> String {
        self.history[59].map_or_else(|| "—".into(), |n| format!("{n} %"))
    }

    pub fn capacities(&self) -> [Option<Capacity>; 2] {
        [self.previous.memory, self.previous.disk]
    }

    pub fn sort_by(&mut self, sort: Sort) {
        self.sort = sort;
        self.processes.sort_by(|a, b| match sort {
            Sort::Cpu => b
                .cpu
                .partial_cmp(&a.cpu)
                .unwrap_or(std::cmp::Ordering::Equal),
            Sort::Memory => b.mib.total_cmp(&a.mib),
        });
    }

    fn apply(&mut self, next: Snapshot) {
        self.history.rotate_left(self.steps);
        self.history[60 - self.steps..].fill(None);
        if self.steps > 1 {
            self.previous = Snapshot::default();
        }
        let prev = &self.previous;
        let load = |i: usize| next.ticks[i]?.load(prev.ticks[i]?);
        self.history[59] = load(0);
        self.cores = std::array::from_fn(|i| load(i + 1));
        let elapsed = next.ticks[0]
            .zip(prev.ticks[0])
            .and_then(|(a, b)| a.total.checked_sub(b.total))
            .filter(|n| *n > 0);
        self.processes = next
            .tasks
            .iter()
            .map(|(pid, t)| {
                // A recycled PID has no baseline until the next sample.
                let cpu = prev
                    .tasks
                    .get(pid)
                    .filter(|old| t.start == old.start)
                    .and_then(|old| {
                        Some(
                            (t.ticks.checked_sub(old.ticks)? as f32 * 100. / elapsed? as f32)
                                .min(100.),
                        )
                    });
                Process {
                    name: t.name.clone(),
                    cpu,
                    mib: t.rss as f32 / 1024.,
                }
            })
            .collect();
        self.previous = next;
        self.sort_by(self.sort);
    }

    pub fn poll(&mut self, now: Instant, visible: bool, processes: bool) -> bool {
        let Some(read) = self.reader else {
            return false;
        };
        if !visible || !processes {
            self.process_reply = false;
            self.processes.clear();
            if let Some(query) = &mut self.pending {
                query.processes = false;
            }
        }
        if !visible {
            if self.last.take().is_some() {
                self.previous = Snapshot::default();
                self.history.fill(None);
                self.cores.fill(None);
            }
            return false;
        }
        let mut changed = false;
        if let Some(query) = &self.pending {
            if !query.job.is_finished() {
                return false;
            }
            let query = self.pending.take().unwrap();
            let mut sample = query.job.join().ok().flatten().unwrap_or_default();
            if self.last.is_some() {
                // A summary request can finish after the process page opens.
                // Only a reply for this visit ends its initial loading state.
                self.process_reply = query.processes;
                if !query.processes {
                    sample.tasks.clear();
                }
                self.apply(sample);
                changed = true;
            }
        }
        // Keep the cadence aligned even when the display polls at irregular intervals.
        let slot = self.last.unwrap_or(now);
        let seconds = now.saturating_duration_since(slot).as_secs();
        if self.last.is_some() && seconds == 0 {
            return changed;
        }
        self.steps = seconds.clamp(1, 60) as usize;
        self.last = Some(slot + Duration::from_secs(seconds));
        self.pending = thread::Builder::new()
            .name("diagnostics".into())
            .spawn(move || read(processes))
            .ok()
            .map(|job| Query { job, processes });
        if self.pending.is_none() {
            self.process_reply = processes;
            self.apply(Snapshot::default());
            return true;
        }
        changed
    }
}

#[cfg(test)]
mod tests;
