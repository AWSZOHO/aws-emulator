// SPDX-License-Identifier: CC0-1.0

//! The CLOCK that advances an accepted asynchronous invocation, with no further call
//! behind it.
//!
//! # The rule this module implements
//!
//! An asynchronous invocation RUNS once it is accepted. Its result is an artifact written
//! to the caller's own Amazon S3 location, and the whole point of the asynchronous API is
//! that the work happens while the client is away: a caller may submit an invocation, never
//! call this service again, and collect the output out of its own bucket — or let another
//! component (an event rule, a bucket notification, another account's reader) collect it.
//! So the transition out of the one non-terminal status the modelled `AsyncInvokeStatus`
//! carries, and the delivery that transition owes, cannot wait for somebody to ASK about the
//! invocation: they fall due a fixed span after the submitting call and are owed at that
//! instant whether or not anybody polls.
//!
//! # How it runs here
//!
//! [`drive_async_invoke_clock`] starts ONE in-process task per store. It waits for the
//! earliest instant the store owes a transition at, materialises what is then due through
//! the SAME settle every reporting operation takes
//! ([`super::async_invoke_output::settle_due_invocations`]) and stands down once the store
//! owes nothing. Nothing about WHEN a transition happens changes: the settle applies only
//! what the stored due instant has already made due, so a caller reading before that instant
//! still sees `InProgress`, and the record still states the instant the transition was due
//! at rather than the instant anything ran. The task waits for the clock so that no request
//! has to.
//!
//! With no async runtime to spawn onto — a store driven from a synchronous test, say — there
//! is no pump, and the transitions are materialised by the next reporting operation instead,
//! exactly as before.

use super::*;

/// The shortest one wake-up of the pump waits.
///
/// A due instant already in the past is materialised on the NEXT wake-up rather than at this
/// one's instant, so the pump always hands the runtime back and a wake-up that materialises
/// nothing cannot turn the loop into a spin. It is far below
/// [`super::ASYNC_INVOKE_SETTLE_MILLIS`], so it delays no transition noticeably.
const MIN_CLOCK_WAIT_MILLIS: i64 = 5;

/// The longest one wake-up of the pump waits before it looks at the store again.
///
/// Every transition this clock owes falls due [`super::ASYNC_INVOKE_SETTLE_MILLIS`] after
/// the call that started it, so a wait is never near this value; it is a backstop, so a due
/// instant far in the future cannot park the pump indefinitely.
const MAX_CLOCK_WAIT_MILLIS: i64 = 5_000;

/// How many wake-ups one pump makes before it stands down.
///
/// A backstop, not a budget: the transitions the store owes are already finite — one per
/// accepted invocation, and the store is capped by [`super::MAX_ASYNC_INVOKE_RECORDS`] — and
/// every wake-up either materialises a transition or clears the due instant that woke it.
/// The cap guarantees termination even if a record the settle cannot place were to leave its
/// due instant standing, and the next submission starts a fresh pump.
const MAX_CLOCK_WAKE_UPS: usize = 4_096;

/// The claim of the single clock pump a store runs, held on the store itself so at most one
/// pump ever drives it.
#[derive(Debug, Default)]
pub struct ClockPump {
    /// Whether a pump holds the claim right now.
    running: bool,
    /// Which claim it is, so a pump releases its OWN and never a later pump's.
    generation: u64,
    /// The claim holder's task, kept so a pump it replaces is aborted rather than merely
    /// forgotten.
    task: Option<::tokio::task::JoinHandle<()>>,
}

impl ComAmazonawsBedrockruntimeAmazonbedrockfrontendserviceState {
    /// The earliest instant at which this store owes an asynchronous invocation's terminal
    /// transition, or `None` when it owes none.
    ///
    /// Only an invocation still in the one non-terminal status owes one: a terminal record
    /// is never moved again ([`Self::settle_async_invoke`]).
    pub fn next_async_invoke_due_at(&self) -> Option<i64> {
        self.async_invokes
            .values()
            .filter(|record| record.status == AsyncInvokeStatus::InProgress)
            .map(|record| record.settles_at)
            .min()
    }

    /// The instant the pump holding `generation` waits for next, releasing that claim and
    /// answering `None` once the store owes nothing.
    ///
    /// Reading the next due instant and standing down happen in ONE critical section, so an
    /// invocation submitted between the two cannot be left to the next caller: a submission
    /// that observes the claim still held is one whose due instant this pump has not read
    /// yet.
    fn next_async_invoke_due_or_release_pump(&mut self, generation: u64) -> Option<i64> {
        match self.next_async_invoke_due_at() {
            Some(due) => Some(due),
            None => {
                self.release_async_invoke_clock(generation);
                None
            }
        }
    }

    /// Claim the single clock pump for this store: the claim's GENERATION when the caller
    /// may start one, `None` when one is already running.
    fn start_async_invoke_clock(&mut self) -> Option<u64> {
        if self.async_invoke_clock.running {
            return None;
        }
        self.async_invoke_clock.running = true;
        self.async_invoke_clock.generation = self.async_invoke_clock.generation.wrapping_add(1);
        Some(self.async_invoke_clock.generation)
    }

    /// Release the claim `generation` took — and ONLY that one, so a pump that ended on the
    /// wake-up cap cannot clear a claim a pump started since is holding.
    fn release_async_invoke_clock(&mut self, generation: u64) {
        if self.async_invoke_clock.generation == generation {
            self.async_invoke_clock.running = false;
        }
    }

    /// Keep the task of the pump that took the claim `generation`, aborting the earlier
    /// pump's task it replaces.
    ///
    /// A task handle exists only once the task is spawned, so it cannot be stored in the
    /// critical section its claim was taken in and may arrive after a LATER pump took the
    /// claim. Such a handle belongs to a pump that has already stood down, so it is aborted
    /// and nothing installed: replacing unconditionally would abort the pump now driving
    /// this store, and an aborted pump releases nothing — its claim would be held for good,
    /// leaving every transition the clock owes to whoever calls next.
    fn set_async_invoke_clock(&mut self, generation: u64, task: ::tokio::task::JoinHandle<()>) {
        if !self.async_invoke_clock.running || self.async_invoke_clock.generation != generation {
            task.abort();
            return;
        }
        if let Some(previous) = self.async_invoke_clock.task.replace(task) {
            previous.abort();
        }
    }
}

/// Advance every accepted asynchronous invocation as the clock makes its transition due,
/// with no further call from anybody.
///
/// Call it with no guard of this service's store held, from the operation that ACCEPTS an
/// invocation: the work the invocation was accepted for is what the pump then carries out.
pub fn drive_async_invoke_clock<Eng: Send + Sync + 'static>(engine: &::std::sync::Arc<Eng>) {
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let Some(generation) = state.lock().start_async_invoke_clock() else {
        return;
    };
    let engine = ::std::sync::Arc::clone(engine);
    let pumped = ::engine::ServiceState::clone(&state);
    let task = runtime.spawn(async move {
        // `true` only if the wake-up cap below is what ended the loop; a pump that ran out
        // of work has already released its claim inside the one critical section that
        // observed it.
        let mut capped = true;
        for _ in 0..MAX_CLOCK_WAKE_UPS {
            let Some(due) = state
                .lock()
                .next_async_invoke_due_or_release_pump(generation)
            else {
                capped = false;
                break;
            };
            // Every wake-up waits, even for an instant already past: that is what keeps the
            // backstop above from costing a CPU-bound spin, and it hands the runtime back
            // between wake-ups.
            let wait =
                (due - super::now_millis()).clamp(MIN_CLOCK_WAIT_MILLIS, MAX_CLOCK_WAIT_MILLIS);
            ::tokio::time::sleep(::std::time::Duration::from_millis(
                u64::try_from(wait).unwrap_or(1),
            ))
            .await;
            super::async_invoke_output::settle_due_invocations(&*engine, super::now_millis())
                .await;
        }
        if capped {
            // Only THIS pump's claim, so a pump started since keeps holding its own.
            state.lock().release_async_invoke_clock(generation);
        }
    });
    pumped.lock().set_async_invoke_clock(generation, task);
}
