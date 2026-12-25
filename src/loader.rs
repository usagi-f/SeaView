//! Decodes pages on worker threads, most urgent first.

use crate::book::Source;
use crate::decode::{Pixels, decode, factory};
use crate::layout::Fit;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::Result;

/// Posted to the window when `Loader::take` has something new.
pub const WM_LOADED: u32 = WM_APP + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// Identifies the book, so that pages of an earlier one can be told apart.
    pub book: u64,
    pub page: usize,
    pub fit: Fit,
    /// How many times the page is magnified at most.
    pub detail: u32,
}

pub struct Job {
    pub key: Key,
    pub source: Source,
}

pub struct Loaded {
    pub key: Key,
    pub result: Result<Pixels>,
}

#[derive(Default)]
struct State {
    queue: Vec<Job>,
    running: Vec<Key>,
    done: Vec<Loaded>,
    closing: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

pub struct Loader {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Loader {
    pub fn new(hwnd: HWND) -> Self {
        let shared = Arc::new(Shared::default());
        // More threads would only compete with the page that the reader is waiting for.
        let count = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 3));
        let hwnd = hwnd.0 as usize;
        let start = |_| {
            let shared = shared.clone();
            let run = move || run(&shared, HWND(hwnd as *mut _));
            // Deeply nested SVGs need more than the usual 2 MB. Unused stack costs nothing.
            std::thread::Builder::new().stack_size(16 << 20).spawn(run).unwrap()
        };
        let threads = (0..count).map(start).collect();
        Self { shared, threads }
    }

    /// Replaces the jobs that have not been started. The most urgent one comes first.
    pub fn set_jobs(&self, jobs: Vec<Job>) {
        let mut state = self.shared.state.lock().unwrap();
        // Dropping a job can close an archive, so do it after releasing the lock.
        let old = std::mem::replace(&mut state.queue, jobs);
        let State { queue, running, done, .. } = &mut *state;
        queue.retain(|job| !running.contains(&job.key) && done.iter().all(|d| d.key != job.key));
        drop(state);
        drop(old);
        self.shared.changed.notify_all();
    }

    pub fn take(&self) -> Vec<Loaded> {
        std::mem::take(&mut self.shared.state.lock().unwrap().done)
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().closing = true;
        self.shared.changed.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn run(shared: &Shared, hwnd: HWND) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let factory = factory();
    let mut state = shared.state.lock().unwrap();
    while !state.closing {
        if state.queue.is_empty() {
            state = shared.changed.wait(state).unwrap();
            continue;
        }
        let Job { key, source } = state.queue.remove(0);
        state.running.push(key);
        drop(state);

        let result = match &factory {
            Ok(factory) => decode(factory, &source, key.fit, key.detail),
            Err(error) => Err(error.clone()),
        };
        drop(source);

        state = shared.state.lock().unwrap();
        state.running.retain(|k| *k != key);
        state.done.push(Loaded { key, result });
        let _ = unsafe { PostMessageW(Some(hwnd), WM_LOADED, WPARAM(0), LPARAM(0)) };
    }
}
