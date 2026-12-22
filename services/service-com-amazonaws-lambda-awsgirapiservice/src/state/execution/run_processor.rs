// SPDX-License-Identifier: CC0-1.0

//! How much PROCESSOR time ONE run's handler has really spent, as the HOST measures it.
//!
//! The span a function's `Timeout` allows is "the amount of time (in seconds) that Lambda allows
//! a function to run before stopping it", and what it bounds is the HANDLER's own doing. This
//! host's WALL CLOCK cannot state that doing: it passes while a run's thread is the one being
//! scheduled and it passes just as fast while every other run of this process, every other suite
//! of a build and everything else on the host is, so a span of it is a reading of how loaded the
//! host is rather than of what the handler did. Processor time is given to a thread only while
//! that thread is RUNNING, so this is the reading of the handler's own work — the same figure on
//! an idle host and on one carrying a hundred other runs.
//!
//! Every reading of a run's own thread is that THREAD's and can be taken only from it
//! ([`::python_guest_substrate::thread_processor_nanos`]), so the run's own engine takes them
//! ([`super::python::Bounds::step`], [`super::node::Bounds::step`]) and PUBLISHES the figure
//! here, where the host's own watch over the run reads it without being able to take it
//! ([`Processor::spent`]). A run sitting in one long native call publishes none, which is what
//! the ceiling on the host time one run may take is for ([`super::HOST_WAIT_CEILING`]).
//!
//! The same reading for both engines ([`super::python`], [`super::node`]), for the same reason
//! the memory reading is one ([`super::run_memory`]): what a handler is judged to have spent
//! cannot depend on which language it is written in.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// How much processor time THIS thread has been given, in nanoseconds.
///
/// The reading is the SHARED one of this emulator's Python substrate, so what a run of a
/// function's handler is judged to have worked and what a run of a MicroVM's guest is judged to
/// have worked are the same figure taken the same way.
fn thread_processor_nanos() -> u64 {
    ::python_guest_substrate::thread_processor_nanos()
}

/// How many of a run's traced events pass between two readings of its processor time, once its
/// work is worth reading at all.
///
/// The reading is a call to the host, so it is taken every so many events rather than at each
/// one: what it measures is a SPAN, and a span read a few hundred events late is a span read at
/// the same figure. Every bound judged on it is still read at every event, from the figure the
/// run's thread last published here. A run whose phase cannot have spent its span on work yet
/// takes none of these readings at all ([`super::python::Bounds::work_could_be_spent`]), so a
/// handler that answers inside its span costs one reading — its baseline — and no more.
pub(super) const SAMPLE_EVENTS: u64 = 256;

/// What ONE run's handler has spent of the processor: the baseline its own thread took when its
/// phase began, and the last figure that thread published.
///
/// The baseline is taken by the FIRST reading rather than at construction, because these bounds
/// are built on the thread that admits the invocation and the handler runs on the run's own
/// thread: a baseline taken anywhere but on that thread is another thread's figure, and the
/// difference between two threads' figures says nothing at all.
#[derive(Debug)]
pub(super) struct Processor {
    /// What the run's own thread had been given when it took the first reading of this phase.
    baseline: AtomicU64,
    /// How much it has been given since, as that thread last published it, in nanoseconds.
    spent: AtomicU64,
    /// Whether the baseline has been taken — whether a reading of this run exists at all.
    measured: AtomicBool,
}

impl Processor {
    /// A measurement of a run whose own thread has taken no reading yet, which is a run that
    /// has spent nothing of the processor as far as anything can tell.
    pub(super) fn new() -> Self {
        Self {
            baseline: AtomicU64::new(0),
            spent: AtomicU64::new(0),
            measured: AtomicBool::new(false),
        }
    }

    /// Take a reading, ON THE RUN'S OWN THREAD: the first marks the baseline every later reading
    /// is taken against, and each one after it publishes what the run has spent since.
    pub(super) fn sample(&self) {
        let reading = thread_processor_nanos();
        if !self.measured.load(Ordering::SeqCst) {
            self.baseline.store(reading, Ordering::Relaxed);
            // Last, so no figure is published against a baseline that has not been stored yet.
            self.measured.store(true, Ordering::SeqCst);
            return;
        }
        self.spent.store(
            reading.saturating_sub(self.baseline.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );
    }

    /// Whether a reading of this run has been taken at all — whether the baseline its later
    /// readings are measured against was marked by the run's own thread.
    ///
    /// Read without taking a reading, so the thread that would take one can tell whether it
    /// still has to.
    pub(super) fn measured(&self) -> bool {
        self.measured.load(Ordering::SeqCst)
    }

    /// How much processor time the run has spent since that baseline, as its own thread last
    /// published it — readable from ANY thread, which is what lets the host's watch over the run
    /// judge the span without taking a reading it cannot take.
    pub(super) fn spent(&self) -> Duration {
        Duration::from_nanos(self.spent.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much processor time the working thread of the rule below spends before the readings
    /// are compared. Small enough to be over in a moment on any host, and far above the figure a
    /// thread that only waits for it can accrue.
    const WORKED: Duration = Duration::from_millis(200);

    /// How much of that the thread that did nothing may be charged at most: a share small enough
    /// that a reading of the wall clock — which passes for both threads alike — could never
    /// satisfy it.
    const SHARE: u32 = 4;

    /// A bounded chunk of work the compiler cannot drop, so a thread asking for processor time
    /// really spends some.
    fn worked_on() -> u64 {
        let mut total: u64 = 0;
        for value in 0..10_000_u64 {
            total = total.wrapping_add(::std::hint::black_box(value).wrapping_mul(2_654_435_761));
        }
        ::std::hint::black_box(total)
    }

    /// Spend processor time on this thread until `wanted` of it has been published, and answer
    /// the figure reached.
    ///
    /// A poll loop over the CONDITION — the reading itself — rather than a span of this host's
    /// time: how long the work takes is the host's business and what is waited for is the
    /// reading.
    fn spend(processor: &Processor, wanted: Duration) -> Duration {
        processor.sample();
        loop {
            let _ = worked_on();
            processor.sample();
            let spent = processor.spent();
            if spent >= wanted {
                return spent;
            }
        }
    }

    /// RULE: the figure a run is charged for its own work is the processor time ITS OWN thread
    /// was given, so a thread that spent the processor is charged what it spent and a thread
    /// that only waited for another one is charged next to nothing — however long that wait
    /// took of this host's wall clock.
    #[test]
    fn the_figure_is_the_runs_own_threads_processor_time() {
        // The run under test takes its baseline and then does nothing at all but wait for the
        // other thread to spend the processor.
        let waiting = Processor::new();
        waiting.sample();
        let worked = ::std::thread::spawn(|| {
            let working = Processor::new();
            spend(&working, WORKED)
        })
        .join()
        .expect("the working thread ended");
        waiting.sample();
        let charged = waiting.spent();

        assert!(
            worked >= WORKED,
            "case a thread that spent the processor: expected at least {WORKED:?} charged to it, \
             got {worked:?}"
        );
        assert!(
            charged.saturating_mul(SHARE) < worked,
            "case a thread that only waited: expected far less than the {worked:?} the working \
             thread spent, got {charged:?}"
        );
    }

    /// RULE: a run whose thread has taken no reading has spent nothing, so the figure a bound is
    /// judged on is never another thread's.
    #[test]
    fn a_run_with_no_reading_of_its_own_has_spent_nothing() {
        let processor = Processor::new();
        assert_eq!(
            processor.spent(),
            Duration::ZERO,
            "case no reading taken: expected nothing charged, got {:?}",
            processor.spent()
        );
        // And the FIRST reading is the baseline, not a span: a run that has just reached its own
        // code is charged nothing, whatever its thread had already been given.
        processor.sample();
        assert_eq!(
            processor.spent(),
            Duration::ZERO,
            "case the baseline reading: expected nothing charged, got {:?}",
            processor.spent()
        );
    }
}
