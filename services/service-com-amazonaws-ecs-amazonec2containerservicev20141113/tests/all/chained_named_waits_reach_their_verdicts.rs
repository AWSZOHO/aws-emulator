// SPDX-License-Identifier: CC0-1.0

//! What a CHAIN of containers run one after another costs a client that is waiting for the last
//! of their verdicts, when each of their programs NAMES a wait of its own.
//!
//! RULE under test: **the wall clock this emulator spends on one wait a container's program names
//! is its own bounded reading of those seconds and never the seconds themselves — past the window
//! a client WATCHING what the container holds samples that hold over, the reading is strictly
//! SHORTER than the wait named, while never falling inside that window — so a client whose own
//! work is SERIALISED behind a chain of such containers (one per index of an array ordered by a
//! dependency, one per turn of a queue that admits one at a time, one per unit of a scarce
//! resource) reaches the LAST of their verdicts inside one budget of its own, and not only the
//! first.**
//!
//! Both halves of that reading are the same function, `state::wait_ceiling`: `sleep` is specified
//! to "suspend execution for at least the integral number of seconds specified by the `time`
//! operand" (POSIX), so the seconds a program names are work it declares and the container has
//! not ended while one of its waits is outstanding — but the seconds are the REQUEST's own words,
//! so what they cost of this emulator's wall clock is a reading of them and not the number
//! itself. A reading that answered the named seconds in full handed the request the wall clock of
//! every client behind that container: a chain of a handful of links spent the best part of a
//! minute before the first one of them was even over.
//!
//! What this suite adds over [`crate::container_wait_ceiling`], which pins the reading of ONE
//! wait row by row, is the consequence for the CHAIN — the shape every serialising client of this
//! emulator has, and the one the reading is sized against. The end-to-end faces of it are pinned
//! where the chains are really run: `service-com-amazonaws-batch-awsbatchv20160810`'s
//! `sequential_array_children_run_in_index_order.rs` (the children of one array, ordered by a
//! `SEQUENTIAL` dependency onto capacity that would have held them all at once) and
//! `core/router/tests/all/batch_held_unit_outlasts_a_clients_reads.rs` (two claimants of a single
//! consumable unit, read while one of them holds it).
//!
//! Nothing here asserts on elapsed time and nothing sleeps: the rule is a pure function of the
//! seconds a wait names, so the rows state chains of it and the invariants are swept across the
//! whole range rather than sampled at random.

use std::time::Duration;

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::{
    wait_ceiling, CONTAINER_WORK_SPAN,
};

/// One budget a client holds itself to for the whole chain it is waiting behind.
///
/// A minute and a half, which is the order of a client's own patience for a workload it submitted
/// and then polls — and the whole point of the reading under test: the chain's verdicts have to
/// arrive inside a budget of the CLIENT's rather than inside one the request's own seconds decide.
/// One link costs at most the window a watching client judges its hold over ([`WATCHING_WINDOW`],
/// the floor under the reading) plus its own control plane, so a chain of a handful of links fits
/// inside it however many seconds each of their programs names.
const CLIENT_BUDGET: Duration = Duration::from_secs(90);

/// The window a client WATCHING one container's hold samples it over: several reads about a
/// second apart, which is the cadence such a client is driven at (the suites that read a held
/// consumable unit sample it so, and so does the AWS Batch client that judges a consumable
/// resource's single unit). The reading may never answer less than this for a wait that names at
/// least this much, because a hold that ran out inside the window would read as released while the
/// client was still watching it held.
const WATCHING_WINDOW: Duration = Duration::from_secs(3);

/// The budget a client allows the workload it SUBMITTED and then polls: a minute, which is what
/// the chains the API's own ordered forms produce are judged against — a client that submits an
/// ordered array and waits for it allows the whole array about that much before it gives up.
const POLLING_CLIENT_BUDGET: Duration = Duration::from_secs(60);

/// What ONE link of a chain costs beside the wait its program names: the spans its own control
/// plane takes to place it, to start the task its container runs as and to report the verdict the
/// next link waits for.
///
/// Two of this emulator's work spans, which is the order those transitions take; it is in the
/// budget arithmetic below so that what is asserted is the client's whole wait and not the waits
/// alone.
const LINK_CONTROL_PLANE: Duration = Duration::from_secs(CONTAINER_WORK_SPAN.as_secs() * 2);

/// One row: a chain of containers run one after another, and the seconds each one's program names.
struct Chain {
    case: &'static str,
    /// How many containers the client's work is serialised behind.
    links: u32,
    /// The seconds the wait in each link's program names.
    names_seconds: u64,
}

/// The rows differ along what the rule generalises over: HOW MANY links the chain has and HOW
/// MANY seconds each link names — including a link that names exactly the watching window, where
/// the floor under the reading decides, ones that name less than four times it, where the floor
/// decides for them too, and ones that name the band a dwelling workload is written in, where the
/// ordered reading takes over.
const CHAINS: &[Chain] = &[
    Chain {
        // The shape of an array whose children are ordered one at a time by a dependency.
        case: "three links each naming fifteen seconds",
        links: 3,
        names_seconds: 15,
    },
    Chain {
        case: "four links each naming ten seconds",
        links: 4,
        names_seconds: 10,
    },
    Chain {
        case: "two links each naming half a minute",
        links: 2,
        names_seconds: 30,
    },
    Chain {
        // The shape of two claimants of one unit of a scarce resource, each naming the band such
        // a workload is written in.
        case: "two links each naming forty seconds",
        links: 2,
        names_seconds: 40,
    },
    Chain {
        // Past four times the window, so the ordered reading rather than the floor decides.
        case: "two links each naming two minutes",
        links: 2,
        names_seconds: 120,
    },
    Chain {
        // Exactly at the window, which is the shortest wait the reading never shortens.
        case: "three links each naming the watching window",
        links: 3,
        names_seconds: 3,
    },
    Chain {
        // Past four times the window, where the ordered reading rather than the floor decides.
        case: "three links each naming six times the watching window",
        links: 3,
        names_seconds: 18,
    },
];

/// The chain shapes the API's OWN ordered forms produce, each with the links a client is
/// serialised behind and the seconds every link's program names.
///
/// These are the chains a client submits and then polls for as ONE workload — the children of an
/// array ordered by a `SEQUENTIAL` dependency, the claimants queued behind one unit of a scarce
/// resource — so the whole chain has to reach its last verdict inside [`POLLING_CLIENT_BUDGET`],
/// not merely inside the patience a client has for an unbounded batch of work.
const SUBMITTED_CHAINS: &[Chain] = &[
    Chain {
        // The shape an ordered array of three children whose programs each dwell produces.
        case: "a three-child ordered array whose children each name fifteen seconds",
        links: 3,
        names_seconds: 15,
    },
    Chain {
        // Two claimants of one unit of a scarce resource, the second admitted only once the
        // first releases it.
        case: "two claimants of one unit, each naming half a minute",
        links: 2,
        names_seconds: 30,
    },
    Chain {
        case: "a four-child ordered array whose children each name five seconds",
        links: 4,
        names_seconds: 5,
    },
    Chain {
        case: "a six-child ordered array whose children each name one second",
        links: 6,
        names_seconds: 1,
    },
];

/// RULE: the last verdict of a chain of containers whose programs each name a wait arrives inside
/// one budget of the client's — the chain pays this emulator's reading of those seconds per link,
/// never the seconds themselves.
#[test]
fn a_chain_of_named_waits_reaches_its_last_verdict_inside_one_client_budget() {
    for chain in CHAINS {
        let case = chain.case;
        let named = Duration::from_secs(chain.names_seconds);
        let spends = wait_ceiling(named);
        let per_link = spends.saturating_add(LINK_CONTROL_PLANE);
        let whole = per_link.saturating_mul(chain.links);
        assert!(
            whole <= CLIENT_BUDGET,
            "case {case:?}: a client serialised behind {} container(s) each naming {named:?} must \
             reach the last verdict inside {CLIENT_BUDGET:?}, got {whole:?} ({spends:?} of wait \
             plus {LINK_CONTROL_PLANE:?} of control plane per link)",
            chain.links
        );
        assert!(
            spends >= named.min(WATCHING_WINDOW),
            "case {case:?}: one link's hold must outlast the {WATCHING_WINDOW:?} a watching \
             client samples it over, got {spends:?} for {named:?}"
        );
        assert!(
            spends <= named,
            "case {case:?}: a wait may never spend more than it named, got {spends:?} for \
             {named:?}"
        );
    }
}

/// RULE, for the chains the API's own ordered forms produce: a client that SUBMITS such a chain
/// and polls for it reaches the last of its verdicts inside the minute it allows that workload —
/// so the reading of one link's named seconds is a fraction of the budget and never the whole of
/// it.
#[test]
fn a_submitted_ordered_chain_reaches_its_last_verdict_inside_a_polling_clients_minute() {
    for chain in SUBMITTED_CHAINS {
        let case = chain.case;
        let named = Duration::from_secs(chain.names_seconds);
        let spends = wait_ceiling(named);
        let per_link = spends.saturating_add(LINK_CONTROL_PLANE);
        let whole = per_link.saturating_mul(chain.links);
        assert!(
            whole <= POLLING_CLIENT_BUDGET,
            "case {case:?}: a client polling for a chain of {} link(s) each naming {named:?} must \
             reach the last verdict inside {POLLING_CLIENT_BUDGET:?}, got {whole:?} ({spends:?} of \
             wait plus {LINK_CONTROL_PLANE:?} of control plane per link)",
            chain.links
        );
        assert!(
            spends >= named.min(WATCHING_WINDOW),
            "case {case:?}: one link's hold must still outlast the {WATCHING_WINDOW:?} a watching \
             client samples it over, got {spends:?} for {named:?}"
        );
    }
}

/// RULE, as the invariant the chains above follow from, swept across the whole range in steps far
/// finer than the work span rather than sampled: a wait NAMING more than the window a watching
/// client samples a hold over is never spent in full — that is what bounds the chain by this
/// emulator's spans instead of by the request's seconds — while no wait is ever shortened into
/// that window, and a longer wait never spends less.
#[test]
fn every_wait_past_the_watching_window_is_spent_short_of_the_seconds_it_named() {
    let mut previous = Duration::ZERO;
    for step in 0..=600_u64 {
        let named = Duration::from_millis(step * 200);
        let spends = wait_ceiling(named);
        assert!(
            spends <= named,
            "case a wait of {named:?}: may never spend more than it named, got {spends:?}"
        );
        assert!(
            spends >= named.min(WATCHING_WINDOW),
            "case a wait of {named:?}: a hold must outlast the {WATCHING_WINDOW:?} a watching \
             client samples it over, got {spends:?}"
        );
        if named > WATCHING_WINDOW {
            assert!(
                spends < named,
                "case a wait of {named:?}: the seconds a request named are never spent in full \
                 past {WATCHING_WINDOW:?}, got {spends:?}"
            );
        }
        assert!(
            spends >= previous,
            "case a wait of {named:?}: a longer wait may never spend less, got {spends:?} after \
             {previous:?}"
        );
        previous = spends;
    }
}
