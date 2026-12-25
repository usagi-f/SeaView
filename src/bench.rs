//! `--bench <report>`: shows every page once, writes timings to a file and exits.

use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

pub struct Bench {
    report: PathBuf,
    first_image: Option<Duration>,
    turned_at: Instant,
    /// The pages measured last, to tell a new page from a repeated frame.
    last: Option<Range<usize>>,
    turns: Vec<Duration>,
    failures: usize,
}

impl Bench {
    pub fn new(report: PathBuf) -> Self {
        Self {
            report,
            first_image: None,
            turned_at: Instant::now(),
            last: None,
            turns: Vec::new(),
            failures: 0,
        }
    }

    pub fn page_requested(&mut self) {
        self.turned_at = Instant::now();
    }

    /// Records pages that have just been presented, or that failed to decode.
    pub fn page_shown(&mut self, pages: Range<usize>, ok: bool) {
        if self.last.as_ref() == Some(&pages) {
            return;
        }
        self.last = Some(pages);
        self.failures += usize::from(!ok);
        if self.first_image.is_none() {
            self.first_image = Some(since_process_start());
        } else {
            self.turns.push(self.turned_at.elapsed());
        }
    }

    pub fn finish(&mut self) -> std::io::Result<()> {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        self.turns.sort();
        let at = |q: f64| {
            let last = self.turns.len().saturating_sub(1) as f64;
            self.turns
                .get((last * q).round() as usize)
                .map_or(0.0, |d| ms(*d))
        };
        let (working_set, peak) = memory();
        let text = format!(
            "startup_to_first_image_ms={:.1}\npage_turns={}\npage_turn_median_ms={:.1}\n\
             page_turn_p95_ms={:.1}\nfailed_pages={}\nworking_set_mb={:.1}\n\
             peak_working_set_mb={:.1}\n",
            ms(self.first_image.unwrap_or_default()),
            self.turns.len(),
            at(0.5),
            at(0.95),
            self.failures,
            working_set,
            peak,
        );
        std::fs::write(&self.report, text)
    }
}

/// Time since Windows created this process, so loader time is included.
fn since_process_start() -> Duration {
    let (mut created, mut unused) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [exit, kernel, user] = &mut unused;
    if unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, exit, kernel, user) }.is_err() {
        return Duration::ZERO;
    }
    // FILETIME counts 100 ns units since 1601; Unix time starts 11,644,473,600 s later.
    let ticks = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
    let created = Duration::from_nanos((ticks - 116_444_736_000_000_000) * 100);
    std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .saturating_sub(created)
}

fn memory() -> (f64, f64) {
    let mut info = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of_val(&info) as u32;
    let _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut info, size) };
    let mb = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
    (mb(info.WorkingSetSize), mb(info.PeakWorkingSetSize))
}
