// SPDX-License-Identifier: CC0-1.0

//! Which reading of the AppConfig control plane decides what a session's poll CHAIN owes.
//!
//! RULE: a chain's withdrawal — when the refusal a withdrawn triple owes it falls due, and
//! whether it owes one at all — is what the LATEST resolution of that triple says it is. A
//! poll resolves the control plane with no guard of this store held, so two polls of one
//! chain can be inside that window at once and the one that reaches the store second may be
//! carrying the OLDER reading: its verdict is therefore weighed, under the guard it records
//! its rotation under, against the resolution the chain's own state was decided from
//! ([`Session::withdrawal_resolved_at`]), and a reading older than that one neither records a
//! deadline nor clears one. So no number of polls in flight across a withdrawal can postpone
//! the refusal, and no number of polls in flight across a restoration can impose one.
//!
//! The end-to-end statements of the same rule, through `GetLatestConfiguration` itself, are
//! the parked-poll rows at the end of
//! `tests/all/deletion_does_not_break_a_bound_session.rs`.

use std::time::{Duration, SystemTime};

use super::*;

/// How far apart the two resolutions of a row are taken: longer than any clock granularity
/// and far shorter than the token lifetime, so which of the two is the later one is never in
/// doubt.
const APART: Duration = Duration::from_secs(10);

/// One resolution of a session's triple, as a poll takes it against the control plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resolved {
    /// The triple no longer resolves, so the poll is served from what the session is bound
    /// to and the chain owes the refusal.
    Withdrawn,
    /// The control plane answers for the triple, so nothing is withdrawn from the chain.
    Held,
}

impl Resolved {
    /// Record this resolution, taken at `resolved_at`, on the chain `token` belongs to, as
    /// the poll that took it rotates at that same instant.
    fn record(
        self,
        store: &mut ComAmazonawsAppconfigdataAppconfigdataState,
        token: &str,
        resolved_at: SystemTime,
    ) -> ChainWithdrawal {
        match self {
            Self::Withdrawn => store.withdraw_chain(token, resolved_at, resolved_at),
            Self::Held => store.restore_chain(token, resolved_at),
        }
    }
}

/// One row: the resolution the chain's state was recorded from first (if any), the one that
/// reaches the store next, and what the chain must owe afterwards.
///
/// Each resolution is placed by whether it was taken `APART` BEFORE or after the row's base
/// instant, which is what puts the two in either order.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    first: Option<(Resolved, Taken)>,
    second: (Resolved, Taken),
    /// The resolution the chain's deadline must be one [`WITHDRAWAL_SPAN`] past, and `None`
    /// for a chain that must owe no refusal at all.
    due_one_span_past: Option<Taken>,
    /// The resolution the chain's state must be recorded as decided from.
    decided_by: Taken,
}

/// When one of a row's two resolutions was taken, relative to the row's base instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taken {
    Earlier,
    Later,
}

impl Taken {
    fn instant(self, base: SystemTime) -> SystemTime {
        match self {
            Self::Earlier => base - APART,
            Self::Later => base,
        }
    }
}

/// The rows differ along what the rule generalises over: which verdict each of the two
/// resolutions carried, and — the point of the rule — the ORDER the two were taken in, which
/// is independent of the order they reach the store in.
const ROWS: &[Row] = &[
    Row {
        case: "the first poll of a chain to find the triple withdrawn records the deadline",
        first: None,
        second: (Resolved::Withdrawn, Taken::Later),
        due_one_span_past: Some(Taken::Later),
        decided_by: Taken::Later,
    },
    Row {
        case: "a first poll whose own resolution held leaves the chain owing nothing",
        first: None,
        second: (Resolved::Held, Taken::Later),
        due_one_span_past: None,
        decided_by: Taken::Later,
    },
    Row {
        case: "a later withdrawn poll carries the deadline the chain already holds",
        first: Some((Resolved::Withdrawn, Taken::Earlier)),
        second: (Resolved::Withdrawn, Taken::Later),
        due_one_span_past: Some(Taken::Earlier),
        decided_by: Taken::Later,
    },
    Row {
        case: "a later poll whose resolution held clears the chain's deadline",
        first: Some((Resolved::Withdrawn, Taken::Earlier)),
        second: (Resolved::Held, Taken::Later),
        due_one_span_past: None,
        decided_by: Taken::Later,
    },
    Row {
        case: "a poll whose resolution held, taken before the withdrawal the chain carries",
        first: Some((Resolved::Withdrawn, Taken::Later)),
        second: (Resolved::Held, Taken::Earlier),
        due_one_span_past: Some(Taken::Later),
        decided_by: Taken::Later,
    },
    Row {
        case: "a withdrawn poll taken before the resolution that restored the chain",
        first: Some((Resolved::Held, Taken::Later)),
        second: (Resolved::Withdrawn, Taken::Earlier),
        due_one_span_past: None,
        decided_by: Taken::Later,
    },
    Row {
        case: "a withdrawn poll taken before the withdrawal the chain already carries",
        first: Some((Resolved::Withdrawn, Taken::Later)),
        second: (Resolved::Withdrawn, Taken::Earlier),
        due_one_span_past: Some(Taken::Later),
        decided_by: Taken::Later,
    },
    Row {
        case: "two resolutions taken at the same instant: the one that arrives last stands",
        first: Some((Resolved::Withdrawn, Taken::Later)),
        second: (Resolved::Held, Taken::Later),
        due_one_span_past: None,
        decided_by: Taken::Later,
    },
];

/// A chain of two token entries, as a session and the poll that rotates its token leave the
/// store: both entries carry the same [`Session::chain`], so what one resolution writes for
/// the chain is written for both.
fn chain_of_two_tokens(
    store: &mut ComAmazonawsAppconfigdataAppconfigdataState,
    application: &str,
    now: SystemTime,
) -> (String, String) {
    let bucket = store.mint_rollout_bucket(now);
    let initial = store.start_session(
        application,
        "my-environment",
        "my-profile",
        ResolvedTriple::new(application, "environment-id", "profile-id"),
        None,
        None,
        bucket,
        now,
    );
    let session = store
        .session(&initial)
        .expect("the store holds the session it just started")
        .clone();
    let successor = store.store_session(session, now);
    (initial, successor)
}

#[test]
fn a_chain_owes_what_the_latest_resolution_of_its_triple_says_it_owes() {
    for row in ROWS {
        let case = row.case;
        let base = SystemTime::now();
        let mut store = ComAmazonawsAppconfigdataAppconfigdataState::default();
        let (initial, successor) = chain_of_two_tokens(&mut store, "withdrawn-application", base);
        // A second chain, so what a row writes is asserted to reach the entries of ONE chain:
        // another session's triple is not this one's.
        let (bystander, _) = chain_of_two_tokens(&mut store, "bystander-application", base);
        let bystander_withdrawal = Resolved::Withdrawn.record(&mut store, &bystander, base);

        if let Some((resolved, taken)) = row.first {
            resolved.record(&mut store, &initial, taken.instant(base));
        }
        let (resolved, taken) = row.second;
        // The poll presents the token its own last poll minted, which is the successor here;
        // what it decides is the CHAIN's, so it is asserted on both entries.
        let answered = resolved.record(&mut store, &successor, taken.instant(base));

        let expected = ChainWithdrawal {
            due_at: row
                .due_one_span_past
                .map(|taken| withdrawal_deadline(taken.instant(base))),
            resolved_at: Some(row.decided_by.instant(base)),
        };
        assert_eq!(
            answered, expected,
            "case {case:?}: expected the chain to owe {expected:?}, got {answered:?}"
        );
        for (which, token) in [("the initial", &initial), ("the successor", &successor)] {
            let entry = store
                .session(token)
                .unwrap_or_else(|| panic!("case {case:?}: the store holds {which} token"));
            let held = ChainWithdrawal {
                due_at: entry.withdrawal_due_at,
                resolved_at: entry.withdrawal_resolved_at,
            };
            assert_eq!(
                held, expected,
                "case {case:?}: {which} token of the chain expected {expected:?}, got {held:?}"
            );
        }
        let bystander_entry = store
            .session(&bystander)
            .unwrap_or_else(|| panic!("case {case:?}: the store holds the bystander's token"));
        assert_eq!(
            bystander_entry.withdrawal_due_at, bystander_withdrawal.due_at,
            "case {case:?}: another chain's deadline expected {:?}, got {:?}",
            bystander_withdrawal.due_at, bystander_entry.withdrawal_due_at
        );
    }
}

#[test]
fn a_token_the_store_no_longer_holds_leaves_no_entry_of_its_chain_to_write() {
    let resolved_at = SystemTime::now();
    let rows: &[(&str, Resolved, Option<SystemTime>)] = &[
        (
            "a poll that found the triple withdrawn",
            Resolved::Withdrawn,
            Some(withdrawal_deadline(resolved_at)),
        ),
        ("a poll whose resolution held", Resolved::Held, None),
    ];

    for (case, resolved, expected_due) in rows.iter().copied() {
        let mut store = ComAmazonawsAppconfigdataAppconfigdataState::default();
        let answered = resolved.record(&mut store, "a-token-this-store-never-minted", resolved_at);
        assert_eq!(
            answered.due_at, expected_due,
            "case {case:?}: expected the deadline {expected_due:?}, got {:?}",
            answered.due_at
        );
        assert!(
            store.sessions.is_empty(),
            "case {case:?}: a token the store holds no entry for must leave it holding none, \
             got {} entries",
            store.sessions.len()
        );
    }
}
