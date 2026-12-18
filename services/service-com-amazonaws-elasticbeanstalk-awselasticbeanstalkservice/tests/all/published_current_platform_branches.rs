// SPDX-License-Identifier: CC0-1.0

//! The CURRENT branch of each platform `ListPlatformBranches` publishes.
//!
//! The rule under test: the catalog carries every branch the platform publishes
//! TODAY, so the newest runtime generation of a platform is reported, and because
//! `BranchOrder` is "an ordinal number that designates the order in which platform
//! branches have been added to a platform" where "a larger `BranchOrder` value
//! designates a newer platform branch within the platform", the branch reported
//! FIRST for a platform is that newest one. A catalog whose newest branch is
//! missing answers a client that picks "the newest supported branch of this
//! platform" — the normal way to choose a solution stack — with a stale branch,
//! and shifts every position behind it.
//!
//! SOURCE of the rows: Elastic Beanstalk's own published platform inventory (the
//! "Elastic Beanstalk supported platforms" document), which is what the real
//! `ListPlatformBranches` enumerates. The rows span the runtime families whose
//! newest branch is a current one — including platforms no divergence report
//! cited — and the invariants below are asserted over the WHOLE catalog the
//! server reports, so they hold as it grows.
//!
//! The HTTP harness and the branch reader are [`crate::lifecycle`]'s and
//! [`crate::platform_branches`]', so this suite adds no second copy of either.

use std::collections::BTreeMap;

use crate::lifecycle::Emulator;
use crate::platform_branches::{full_catalog, of_platform, reported, Branch};

/// The branch each of these platforms publishes as its newest: its name, the
/// ordinal it was issued, and the life-cycle state it is published in.
const NEWEST_BRANCHES: &[(&str, &str, i32)] = &[
    (
        ".NET Core on Linux",
        ".NET 11 running on 64bit Amazon Linux 2023",
        11400,
    ),
    ("Docker", "Docker running on 64bit Amazon Linux 2023", 12000),
    (
        ".NET on Windows Server",
        "IIS 10.0 running on 64bit Windows Server 2025",
        10500,
    ),
];

/// A platform's newest branch is the one it publishes FIRST, carrying the highest
/// ordinal of the platform, and it is a branch an account can still deploy on.
#[tokio::test]
async fn each_platform_reports_its_newest_branch_first() {
    let emulator = Emulator::new();

    for (platform_name, branch_name, branch_order) in NEWEST_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let reported_branches = of_platform(&emulator, platform_name).await;
        let names: Vec<&str> = reported_branches
            .iter()
            .map(|branch| branch.branch_name.as_str())
            .collect();
        let newest = reported_branches
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the platform must publish a branch"));
        assert_eq!(
            (
                newest.branch_name.as_str(),
                newest.branch_order,
                newest.lifecycle_state.as_str(),
            ),
            (*branch_name, *branch_order, reported("supported").as_str()),
            "case {case:?}: expected the newest branch first, got {names:?}"
        );
        let highest = reported_branches
            .iter()
            .map(|branch| branch.branch_order)
            .max()
            .unwrap_or_default();
        assert_eq!(
            newest.branch_order, highest,
            "case {case:?}: the branch reported first carries the platform's highest \
             BranchOrder, got {names:?}"
        );
    }
}

/// Within one platform, no two branches share a `BranchOrder` with a DIFFERENT
/// runtime generation above them: the ordinals of a platform descend, so reading
/// the catalog positionally and reading it by ordinal agree.
///
/// Asserted over every platform the server reports, not only the rows above.
#[tokio::test]
async fn every_platform_publishes_its_branches_in_descending_ordinal_order() {
    let emulator = Emulator::new();

    let mut by_platform: BTreeMap<String, Vec<Branch>> = BTreeMap::new();
    for branch in full_catalog(&emulator).await {
        by_platform
            .entry(branch.platform_name.clone())
            .or_default()
            .push(branch);
    }
    assert!(
        !by_platform.is_empty(),
        "expected the catalog to publish at least one platform, got none"
    );

    for (platform_name, branches) in &by_platform {
        let orders: Vec<i32> = branches.iter().map(|branch| branch.branch_order).collect();
        let mut descending = orders.clone();
        descending.sort_unstable_by(|left, right| right.cmp(left));
        assert_eq!(
            orders, descending,
            "case {platform_name:?}: expected descending BranchOrder, got {orders:?}"
        );
    }
}
