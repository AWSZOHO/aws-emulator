// SPDX-License-Identifier: CC0-1.0

//! The CURRENT runtime generation of each platform, and the state an
//! end-of-life branch is published in.
//!
//! The rules under test:
//!
//! * the platform-branch catalog carries the branch set each platform publishes
//!   today, so the current runtime generation of a platform is reported;
//!   `BranchOrder` is "an ordinal number that designates the order in which
//!   platform branches have been added to a platform" where "a larger
//!   `BranchOrder` value designates a newer platform branch within the
//!   platform", so that branch carries the platform's highest ordinal and leads
//!   the list the platform's own filter returns;
//! * a branch the account can still deploy on is `Supported`, and the version
//!   catalog publishes a platform version of it — the two views of the service's
//!   own catalog cannot disagree about a branch;
//! * `LifecycleState` is the branch's OWN state out of the documented set
//!   "`beta` | `supported` | `deprecated` | `retired`", so a branch that has
//!   reached end of life is published `Retired` — the state under which no
//!   environment can be launched — and not `Deprecated`, which means still
//!   usable but discouraged.
//!
//! SOURCE of the rows: Elastic Beanstalk's own published platform inventory (the
//! "Elastic Beanstalk supported platforms" and "Retired platform branches"
//! documents), which is what the real `ListPlatformBranches` enumerates. The
//! rows span every runtime family the catalog publishes, including platforms no
//! divergence report cited, and the invariants are asserted over the WHOLE
//! catalog the server reports so they hold as it grows.
//!
//! The HTTP harness and the branch reader are [`crate::lifecycle`]'s and
//! [`crate::platform_branches`]', so this suite adds no second copy of either.

use std::collections::BTreeSet;

use crate::lifecycle::Emulator;
use crate::platform_branches::{expected_tiers, full_catalog, of_platform, reported, Branch};

/// The branch each platform publishes as its current runtime generation: the
/// platform, the branch name, the ordinal it was issued and whether it runs the
/// worker tier beside the web-server one.
const CURRENT_GENERATIONS: &[(&str, &str, i32, bool)] = &[
    (
        ".NET Core on Linux",
        ".NET 11 running on 64bit Amazon Linux 2023",
        11400,
        true,
    ),
    (
        ".NET on Windows Server",
        "IIS 10.0 running on 64bit Windows Server 2025",
        10500,
        // No worker tier runs on Windows.
        false,
    ),
    ("Docker", "Docker running on 64bit Amazon Linux 2023", 12000, true),
    ("Go", "Go 1 running on 64bit Amazon Linux 2023", 12000, true),
    (
        "Java",
        "Corretto 25 running on 64bit Amazon Linux 2023",
        11400,
        true,
    ),
    (
        "Node.js",
        "Node.js 26 running on 64bit Amazon Linux 2023",
        12400,
        true,
    ),
    ("PHP", "PHP 8.6 running on 64bit Amazon Linux 2023", 12500, true),
    (
        "Python",
        "Python 3.15 running on 64bit Amazon Linux 2023",
        13600,
        true,
    ),
    ("Ruby", "Ruby 4.0 running on 64bit Amazon Linux 2023", 12400, true),
    (
        "Tomcat",
        "Tomcat 11 with Corretto 25 running on 64bit Amazon Linux 2023",
        12800,
        true,
    ),
];

/// Branches that have reached end of life, spanning the platforms that published
/// them: the runtime generation behind a current one, a whole operating-system
/// generation, and the oldest container type of a platform. Every one of them is
/// a branch an environment can no longer be launched on.
const END_OF_LIFE_BRANCHES: &[(&str, &str)] = &[
    (".NET Core on Linux", ".NET 6 running on 64bit Amazon Linux 2023"),
    (
        ".NET on Windows Server",
        "IIS 10.0 running on 64bit Windows Server 2016",
    ),
    (
        ".NET on Windows Server",
        "IIS 10.0 running on 64bit Windows Server Core 2016",
    ),
    ("Docker", "Docker running on 64bit Amazon Linux 2"),
    ("Node.js", "Node.js 20 running on 64bit Amazon Linux 2023"),
    ("PHP", "PHP 8.1 running on 64bit Amazon Linux 2023"),
    ("PHP", "Legacy - PHP 5.3 running on 64bit Amazon Linux"),
    ("Python", "Python 3.8 running on 64bit Amazon Linux 2"),
    ("Ruby", "Ruby 3.2 running on 64bit Amazon Linux 2023"),
];

/// The life-cycle state a branch an account can still deploy on is published in,
/// as a response spells it.
fn deployable_state() -> String {
    reported("supported")
}

/// The branch `branch_name` as the platform's own filter reports it.
fn find<'a>(reported_branches: &'a [Branch], branch_name: &str) -> Option<&'a Branch> {
    reported_branches
        .iter()
        .find(|branch| branch.branch_name == branch_name)
}

#[tokio::test]
async fn every_platform_publishes_the_current_generation_of_its_runtime() {
    let emulator = Emulator::new();

    for (platform_name, branch_name, branch_order, both_tiers) in CURRENT_GENERATIONS {
        let case = format!("{platform_name}/{branch_name}");
        let reported_branches = of_platform(&emulator, platform_name).await;
        let names: Vec<&str> = reported_branches
            .iter()
            .map(|branch| branch.branch_name.as_str())
            .collect();

        // The current generation is published at all, in the state and under the
        // ordinal the catalog issued it.
        let branch = find(&reported_branches, branch_name).unwrap_or_else(|| {
            panic!("case {case:?}: expected the platform to publish this branch, got {names:?}")
        });
        assert_eq!(
            (
                branch.branch_order,
                branch.lifecycle_state.as_str(),
                branch.supported_tiers.clone(),
            ),
            (
                *branch_order,
                deployable_state().as_str(),
                expected_tiers(*both_tiers),
            ),
            "case {case:?}: expected BranchOrder {branch_order} and the deployable state, got \
             {branch:?}"
        );

        // It is the NEWEST branch of the platform, so it carries the platform's
        // highest ordinal and is the entry a positional reader finds first.
        let highest = reported_branches
            .iter()
            .map(|branch| branch.branch_order)
            .max()
            .unwrap_or_default();
        assert_eq!(
            branch.branch_order, highest,
            "case {case:?}: expected the current generation to carry the platform's highest \
             BranchOrder, got {names:?}"
        );
        assert_eq!(
            reported_branches
                .first()
                .map(|branch| branch.branch_name.as_str()),
            Some(*branch_name),
            "case {case:?}: expected the current generation to lead the platform, got {names:?}"
        );
    }
}

#[tokio::test]
async fn the_current_generation_of_a_platform_publishes_a_platform_version() {
    let emulator = Emulator::new();

    for (platform_name, branch_name, _, _) in CURRENT_GENERATIONS {
        let case = format!("{platform_name}/{branch_name}");
        let listed = emulator
            .call(
                "ListPlatformVersions",
                &[
                    ("Filters.member.1.Type", "PlatformBranchName"),
                    ("Filters.member.1.Operator", "="),
                    ("Filters.member.1.Values.member.1", branch_name),
                ],
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200 from ListPlatformVersions, got {} and body {}",
            listed.status, listed.body
        );
        let branch_names = listed.values_at("PlatformSummaryList/member/PlatformBranchName");
        assert!(
            !branch_names.is_empty(),
            "case {case:?}: expected the version catalog to publish a version of this branch, \
             got {}",
            listed.body
        );
        assert!(
            branch_names.iter().all(|reported| *reported == *branch_name),
            "case {case:?}: expected every reported version to belong to this branch, got \
             {branch_names:?}"
        );
        // The branch state a version reports is the branch's own, so the two
        // catalogs agree that this branch can be deployed on.
        let states = listed.values_at("PlatformSummaryList/member/PlatformBranchLifecycleState");
        assert!(
            states
                .iter()
                .all(|state| *state == deployable_state().as_str()),
            "case {case:?}: expected every version to report the branch's deployable state, got \
             {states:?}"
        );
    }
}

#[tokio::test]
async fn an_end_of_life_branch_is_published_retired_rather_than_deprecated() {
    let emulator = Emulator::new();

    for (platform_name, branch_name) in END_OF_LIFE_BRANCHES {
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
            reported("retired"),
            "case {case:?}: expected the end-of-life state, got {:?}",
            branch.lifecycle_state
        );
    }
}

/// A branch the catalog publishes as retired has no version an account can
/// deploy on: no solution stack names it. Asserted over every branch the server
/// reports, not only the rows above, so the distinction between the retired and
/// the deprecated state holds for the whole catalog.
#[tokio::test]
async fn a_retired_branch_publishes_no_solution_stack() {
    let emulator = Emulator::new();

    let catalog = full_catalog(&emulator).await;
    assert!(
        !catalog.is_empty(),
        "expected the catalog to publish at least one branch, got none"
    );

    let listed = emulator.call("ListAvailableSolutionStacks", &[]).await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListAvailableSolutionStacks, got {} and body {}",
        listed.status, listed.body
    );
    let stacks: Vec<String> = listed
        .values_at("SolutionStacks/member")
        .into_iter()
        .map(str::to_string)
        .collect();
    // AWS publishes a branch as "<runtime> running on <os>" and a stack within
    // it as "<os> v<version> running <runtime>", so each stack name reads back
    // as the name of the branch it is a version of.
    let branches_offered: BTreeSet<String> = stacks
        .iter()
        .filter_map(|stack| {
            let (os_and_version, runtime) = stack.split_once(" running ")?;
            let (os, _version) = os_and_version.rsplit_once(" v")?;
            Some(format!("{runtime} running on {os}"))
        })
        .collect();
    // A name this parse does not understand would silently weaken the rule
    // below, so every reported stack must read back as a branch name.
    assert_eq!(
        branches_offered.len(),
        stacks.len(),
        "case \"stack names\": every stack names the branch it is a version of, got {stacks:?}"
    );

    for branch in &catalog {
        // The Packer builder is not a runtime an application is deployed on at
        // all, so it is the one published branch no stack names.
        if !branch.branch_name.contains(" running on ") {
            continue;
        }
        let offered = branches_offered.contains(&branch.branch_name);
        let case = branch.key();
        match branch.lifecycle_state == reported("retired") {
            true => assert!(
                !offered,
                "case {case:?}: a retired branch has no version an account can deploy on, but a \
                 solution stack names it: {stacks:?}"
            ),
            false => assert!(
                offered,
                "case {case:?}: a branch published {:?} must offer a solution stack, got {stacks:?}",
                branch.lifecycle_state
            ),
        }
    }
}
