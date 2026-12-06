// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Scoped thread-pool helpers built solely on `std::thread::scope`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// Stack size for worker threads that parse large Rust modules with `syn`.
pub(crate) const WORKER_STACK_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn worker_count(work_items: usize) -> usize {
    if work_items <= 1 {
        return 1;
    }
    thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(work_items)
}

/// Apply `f` to every element of `items` in parallel, preserving exact input
/// order and returning the first error in input order if any item fails.
pub(crate) fn par_try_map<T, R, E, F>(items: &[T], f: F) -> Result<Vec<R>, E>
where
    T: Sync,
    R: Send,
    E: Send,
    F: Fn(&T) -> Result<R, E> + Sync,
{
    let workers = worker_count(items.len());
    if workers <= 1 {
        return items.iter().map(&f).collect();
    }

    let next_index = AtomicUsize::new(0);
    let mut indexed_results: Vec<(usize, Result<R, E>)> = Vec::with_capacity(items.len());

    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for worker_id in 0..workers {
            let next_ref = &next_index;
            let f_ref = &f;
            let handle = thread::Builder::new()
                .name(format!("arch-scan-{worker_id}"))
                .stack_size(WORKER_STACK_BYTES)
                .spawn_scoped(scope, move || {
                    let mut local = Vec::new();
                    loop {
                        let index = next_ref.fetch_add(1, Ordering::Relaxed);
                        if index >= items.len() {
                            break;
                        }
                        local.push((index, f_ref(&items[index])));
                    }
                    local
                })
                .expect("failed to spawn architecture scan worker thread");
            handles.push(handle);
        }

        for handle in handles {
            indexed_results.extend(
                handle
                    .join()
                    .expect("architecture scan worker thread panicked"),
            );
        }
    });

    indexed_results.sort_by_key(|(index, _)| *index);
    indexed_results
        .into_iter()
        .map(|(_, result)| result)
        .collect()
}
