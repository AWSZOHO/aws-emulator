// SPDX-License-Identifier: CC0-1.0

//! The DEPRECATION WINDOW of a platform branch: the state between support and
//! retirement, and what an account can still do with a branch that is in it.
//!
//! The rules under test:
//!
//! * a branch runs through `PlatformBranchSummary$LifecycleState`'s documented
//!   value set in one direction — "beta | supported | deprecated | retired" —
//!   so `deprecated` is the window in which support for the branch has ended and
//!   its retirement is announced while an account can still launch it, and no
//!   branch reaches retirement without passing through that window: the oldest
//!   runtime generation a platform still offers a version of is published
//!   `Deprecated`, not `Supported` and not `Retired`;
//! * because the run is one-directional and a platform issues its ordinals
//!   oldest-lowest ("a larger `BranchOrder` value designates a newer platform
//!   branch within the platform"), a branch earlier in the life cycle never
//!   ranks BELOW one later in it within the same platform;
//! * a branch in the window is still launchable, so the version catalog
//!   publishes a version of it and that version reports the branch's own state,
//!   while a retired branch publishes none — which makes `supported` and
//!   `deprecated` together exactly the launchable half of the catalog.
//!
//! SOURCE of the rows: Elastic Beanstalk's own published platform inventory (the
//! "Elastic Beanstalk supported platforms" and "Retired platform branches"
//! documents), which is what the real `ListPlatformBranches` enumerates. The
//! rows span the forms the window takes across the catalog — a Linux runtime
//! release, both editions of a Windows Server generation, a JDK distribution, a
//! servlet-container/JDK pairing — and none of them is a branch the divergence
//! report cited; the invariants are asserted over the WHOLE catalog the server
//! reports, so they hold as it grows.
//!
//! The HTTP harness and the branch reader are [`crate::lifecycle`]'s and
//! [`crate::platform_branches`]', so this suite adds no second copy of either.

use std::collections::BTreeSet;

use crate::lifecycle::Emulator;
use crate::platform_branches::{
    filter_params, full_catalog, list, of_platform, reported, Branch, LIFECYCLE_STATES,
};

/// The branches the catalog publishes in the deprecation window: the platform
/// and the branch name, one row per form such a branch takes.
const DEPRECATED_BRANCHES: &[(&str, &str)] = &[
    (".NET Core on Linux", ".NET 8 running on 64bit Amazon Linux 2023"),
    // A Windows Server generation is published in two editions, and the whole
    // generation enters the window together.
    (
        ".NET on Windows Server",
        "IIS 10.0 running on 64bit Windows Server 2019",
    ),
    (
        ".NET on Windows Server",
        "IIS 10.0 running on 64bit Windows Server Core 2019",
    ),
    ("Java", "Corretto 8 running on 64bit Amazon Linux 2023"),
    ("Node.js", "Node.js 22 running on 64bit Amazon Linux 2023"),
    ("PHP", "PHP 8.2 running on 64bit Amazon Linux 2023"),
    ("Python", "Python 3.11 running on 64bit Amazon Linux 2023"),
    ("Ruby", "Ruby 3.3 running on 64bit Amazon Linux 2023"),
    (
        "Tomcat",
        "Tomcat 9 with Corretto 8 running on 64bit Amazon Linux 2023",
    ),
];

/// Branches past the window, for the contrast the rule turns on: a retired
/// branch of a platform that also has one in the window, so the two states are
/// told apart within one platform rather than across the catalog.
const RETIRED_BRANCHES: &[(&str, &str)] = &[
    (".NET Core on Linux", ".NET 6 running on 64bit Amazon Linux 2023"),
    ("Node.js", "Node.js 20 running on 64bit Amazon Linux 2023"),
    ("PHP", "PHP 8.1 running on 64bit Amazon Linux 2023"),
];

/// How far through its life cycle a documented state leaves a branch: released
/// for preview (0), supported (1), deprecated (2), retired (3) — the order
/// `LifecycleState`'s own value set is documented in.
fn stage(reported_state: &str) -> Option<usize> {
    ["Beta", "Supported", "Deprecated", "Retired"]
        .iter()
        .position(|state| *state == reported_state)
}

/// The branch `branch_name` as the platform's own filter reports it.
fn find<'a>(reported_branches: &'a [Branch], branch_name: &str) -> Option<&'a Branch> {
    reported_branches
        .iter()
        .find(|branch| branch.branch_name == branch_name)
}

/// The branch names the VERSION catalog publishes a platform version of, for a
/// request restricted to `branch_name` when one is given and the whole catalog
/// otherwise.
async fn published_versions(
    emulator: &Emulator,
    case: &str,
    branch_name: Option<&str>,
) -> (Vec<String>, Vec<String>) {
    let params: Vec<(&str, &str)> = match branch_name {
        Some(branch_name) => vec![
            ("Filters.member.1.Type", "PlatformBranchName"),
            ("Filters.member.1.Operator", "="),
            ("Filters.member.1.Values.member.1", branch_name),
        ],
        None => Vec::new(),
    };
    let listed = emulator.call("ListPlatformVersions", &params).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected 200 from ListPlatformVersions, got {} and body {}",
        listed.status, listed.body
    );
    let names = listed
        .values_at("PlatformSummaryList/member/PlatformBranchName")
        .into_iter()
        .map(str::to_string)
        .collect();
    let states = listed
        .values_at("PlatformSummaryList/member/PlatformBranchLifecycleState")
        .into_iter()
        .map(str::to_string)
        .collect();
    (names, states)
}

/// RULE: the oldest runtime generation a platform still offers is published in
/// the deprecation window, behind a branch the platform still supports.
#[tokio::test]
async fn the_generation_behind_a_platforms_supported_set_is_published_deprecated() {
    let emulator = Emulator::new();

    for (platform_name, branch_name) in DEPRECATED_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let reported_branches = of_platform(&emulator, platform_name).await;
        let names: Vec<&str> = reported_branches
            .iter()
            .map(|branch| branch.branch_name.as_str())
            .collect();
        let branch = find(&reported_branches, branch_name).unwrap_or_else(|| {
            panic!("case {case:?}: expected the platform to publish this branch, got {names:?}")
        });
        assert_eq!(
            branch.lifecycle_state,
            reported("deprecated"),
            "case {case:?}: expected the deprecation-window state, got {:?}",
            branch.lifecycle_state
        );
        // The window sits BEHIND the branches the platform still supports, so
        // the platform publishes a supported branch above this one.
        let supported_above = reported_branches.iter().any(|other| {
            other.lifecycle_state == reported("supported")
                && other.branch_order > branch.branch_order
        });
        assert!(
            supported_above,
            "case {case:?}: expected a supported branch of the platform above ordinal {}, got \
             {reported_branches:?}",
            branch.branch_order
        );
    }
}

/// RULE: a branch past the window is retired, which is a state of its own — the
/// two are not one.
#[tokio::test]
async fn a_branch_past_the_window_is_published_retired_rather_than_deprecated() {
    let emulator = Emulator::new();

    for (platform_name, branch_name) in RETIRED_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let reported_branches = of_platform(&emulator, platform_name).await;
        let branch = find(&reported_branches, branch_name).unwrap_or_else(|| {
            panic!("case {case:?}: expected the platform to publish this branch, got {reported_branches:?}")
        });
        assert_eq!(
            branch.lifecycle_state,
            reported("retired"),
            "case {case:?}: expected the retired state, got {:?}",
            branch.lifecycle_state
        );
    }
}

/// RULE: the life cycle runs in one direction and a platform's ordinals run
/// oldest-lowest, so within one platform a branch earlier in the life cycle
/// never ranks below one later in it. Asserted over every pair of branches the
/// server reports, so it holds for the whole catalog rather than for the rows
/// above alone.
#[tokio::test]
async fn a_branch_earlier_in_the_life_cycle_never_ranks_below_a_later_one() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;
    assert!(
        !catalog.is_empty(),
        "expected the catalog to publish at least one branch, got none"
    );

    for branch in &catalog {
        let case = branch.key();
        let Some(branch_stage) = stage(&branch.lifecycle_state) else {
            panic!(
                "case {case:?}: expected a documented life-cycle state, got {:?}",
                branch.lifecycle_state
            )
        };
        for other in &catalog {
            if other.platform_name != branch.platform_name {
                continue;
            }
            let Some(other_stage) = stage(&other.lifecycle_state) else {
                continue;
            };
            if branch_stage >= other_stage {
                continue;
            }
            assert!(
                branch.branch_order >= other.branch_order,
                "case {case:?}: a branch published {:?} must not rank below {:?}, which is \
                 published {:?}, got {} against {}",
                branch.lifecycle_state,
                other.branch_name,
                other.lifecycle_state,
                branch.branch_order,
                other.branch_order
            );
        }
    }
}

/// RULE: a branch in the window is still launchable, so the version catalog
/// publishes a version of it reporting the branch's own state, while a retired
/// branch publishes none.
#[tokio::test]
async fn a_branch_in_the_window_still_publishes_a_version_and_a_retired_one_does_not() {
    let emulator = Emulator::new();

    for (platform_name, branch_name) in DEPRECATED_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let (names, states) = published_versions(&emulator, &case, Some(branch_name)).await;
        assert!(
            !names.is_empty(),
            "case {case:?}: expected the version catalog to publish a version of a branch in the \
             deprecation window, got none"
        );
        assert!(
            names.iter().all(|reported| reported == branch_name),
            "case {case:?}: expected every reported version to belong to this branch, got \
             {names:?}"
        );
        assert!(
            states
                .iter()
                .all(|state| *state == reported("deprecated"))
                && !states.is_empty(),
            "case {case:?}: expected every version to report the branch's own state, got \
             {states:?}"
        );
    }

    for (platform_name, branch_name) in RETIRED_BRANCHES {
        let case = format!("{platform_name}/{branch_name}");
        let (names, _) = published_versions(&emulator, &case, Some(branch_name)).await;
        assert!(
            names.is_empty(),
            "case {case:?}: a retired branch has no version an account can deploy on, got \
             {names:?}"
        );
    }
}

/// RULE: `supported` and `deprecated` together are exactly the launchable half
/// of the catalog — the branches the version catalog publishes a version of —
/// so a `LifecycleState` filter over the two selects that half and nothing else.
#[tokio::test]
async fn the_supported_and_deprecated_states_together_select_the_launchable_catalog() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;

    let params = filter_params(
        0,
        "LifecycleState",
        "in",
        &["supported".to_string(), "deprecated".to_string()],
    );
    let answer = list(&emulator, &params).await;
    let selected = crate::platform_branches::branches(&answer, "supported or deprecated");
    // The filter is the SERVER's: it selects exactly the branches whose own
    // state is one of the two.
    let expected: Vec<Branch> = catalog
        .iter()
        .filter(|branch| {
            branch.lifecycle_state == reported("supported")
                || branch.lifecycle_state == reported("deprecated")
        })
        .cloned()
        .collect();
    assert_eq!(
        selected, expected,
        "case \"filter\": expected the two states to select exactly their branches, got \
         {selected:?}"
    );
    assert!(
        selected
            .iter()
            .any(|branch| branch.lifecycle_state == reported("deprecated")),
        "case \"filter\": expected the catalog to publish a branch in the deprecation window, \
         got {selected:?}"
    );

    // ... and that half is the launchable one: a branch that runs an
    // environment tier at all publishes a version exactly when it is in it. A
    // branch that is not a runtime an application is deployed on (the custom
    // platform builder, which supports no tier) runs nothing either way.
    let (published, _) = published_versions(&emulator, "launchable", None).await;
    let published: BTreeSet<String> = published.into_iter().collect();
    for branch in &catalog {
        if branch.supported_tiers.is_empty() {
            continue;
        }
        let case = branch.key();
        let launchable = selected
            .iter()
            .any(|chosen| chosen.branch_name == branch.branch_name);
        assert_eq!(
            published.contains(&branch.branch_name),
            launchable,
            "case {case:?}: a branch published {:?} must {} a platform version, got the \
             published set {published:?}",
            branch.lifecycle_state,
            if launchable { "offer" } else { "offer no" }
        );
    }
}

/// The four documented states partition the catalog, so a state the catalog
/// publishes no branch in answers an empty page: the window is a state like any
/// other, not a gap in the value set.
#[tokio::test]
async fn every_documented_state_selects_exactly_its_own_branches() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;

    let mut selected_total = 0usize;
    for state in LIFECYCLE_STATES {
        let case = *state;
        let params = filter_params(0, "LifecycleState", "=", &[(*state).to_string()]);
        let answer = list(&emulator, &params).await;
        let selected = crate::platform_branches::branches(&answer, case);
        let expected: Vec<Branch> = catalog
            .iter()
            .filter(|branch| branch.lifecycle_state == reported(state))
            .cloned()
            .collect();
        assert_eq!(
            selected, expected,
            "case {case:?}: expected the state to select exactly its branches, got {selected:?}"
        );
        selected_total += selected.len();
    }
    assert_eq!(
        selected_total,
        catalog.len(),
        "case \"partition\": expected the documented states to select every branch exactly once, \
         got {selected_total} of {}",
        catalog.len()
    );
}
