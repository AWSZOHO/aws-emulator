// SPDX-License-Identifier: CC0-1.0

//! The SECURITY UPDATES a guest has PENDING, read the way a fleet scan reads them: through the
//! package manager's `check-update` and `updateinfo` inside the machine.
//!
//! RULE under test: the updates available to a guest are the security advisories its distribution
//! published after the image that guest was launched from was BUILT, and the package manager's
//! `check-update` exits 100 when at least one update matching its filter is available and 0 when
//! none is. So a host launched from a build its family has superseded is behind by strictly more
//! advisories than a host launched from that family's current build, and applying the updates
//! leaves nothing pending.
//!
//! The rows span what the rule generalises over: how old the image the host was launched from is
//! (a superseded build against the current one), which family it is of (the two Amazon Linux
//! families the catalog publishes images of), a distribution that publishes no advisory metadata
//! through these managers at all, and a machine whose image this store holds no record of.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, filters};
use super::instance_metric_publication::{ec2_ok, emulator, p};

/// The instance type every case launches: a current-generation x86-64 type every published
/// x86-64 build of the catalog can be launched on.
const INSTANCE_TYPE: &str = "t3.micro";

/// The published name pattern of the Amazon Linux 2 builds the catalog publishes — the pattern
/// the Amazon EC2 User Guide's own "Find a Linux AMI" resolves that family by, whose version
/// carries the build date.
const AL2_NAME_PATTERN: &str = "amzn2-ami-hvm-2.0.*-x86_64-gp2";

/// The published name pattern of the current Amazon Linux family's x86-64 builds.
const AL2023_NAME_PATTERN: &str = "al2023-ami-2023.*-x86_64";

/// The published name pattern of the Ubuntu Server x86-64 builds, which Canonical publishes under
/// its own form of name.
const UBUNTU_NAME_PATTERN: &str = "ubuntu/images/*-amd64-server-*";

/// An AMI id this store holds no image under, so a machine launched from it holds no package
/// database read here.
const UNKNOWN_IMAGE: &str = "ami-0123456789abcdef0";

/// The probe a patch scan sends a managed node: the exit status of the security check, the number
/// of advisories the listing enumerates, and the operating system the guest reports about itself.
const PROBE: &[&str] = &[
    "yum -q check-update --security >/tmp/cu 2>&1; echo \"CU-RC $?\"",
    "printf 'SEC-ADVISORIES %s\\n' \"$(yum -q updateinfo list security 2>/dev/null | wc -l)\"",
    "printf 'OS %s\\n' \"$(. /etc/os-release; echo $ID-$VERSION_ID)\"",
];

/// The status the package manager's `check-update` exits with when updates ARE available —
/// spelled out here rather than imported, so a wrong constant in the implementation cannot make a
/// case pass.
const UPDATES_AVAILABLE: &str = "100";

/// The status it exits with when none is.
const NO_UPDATES_AVAILABLE: &str = "0";

/// How long the polls below keep asking before giving up: far above the span the move they wait
/// for is owed in, so a loaded host is not what decides a case.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How often they look again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// What one guest answered the probe with: the status of the security check, how many advisories
/// the listing enumerated, and the operating system it reported.
#[derive(Debug)]
struct Probed {
    check_update_status: String,
    advisories: u64,
    operating_system: String,
}

/// The images of the catalog whose published name matches `pattern`, as `(id, CreationDate)`
/// pairs — with the builds the family has DEPRECATED included when `include_deprecated` says so.
async fn published_images(
    router: &MultiServiceRouter,
    case: &str,
    pattern: &str,
    include_deprecated: bool,
) -> Vec<(String, String)> {
    let mut params = vec![p("Owner.1", "amazon")];
    params.extend(filters(&[("name", &[pattern])]));
    if include_deprecated {
        params.push(p("IncludeDeprecated", "true"));
    }
    let body = ec2_ok(router, case, "DescribeImages", &params).await;
    let ids = elements(&body, "imageId");
    let created = elements(&body, "creationDate");
    assert_eq!(
        ids.len(),
        created.len(),
        "case {case:?}: every reported image carries a creation date, got {body}"
    );
    assert!(
        !ids.is_empty(),
        "case {case:?}: the catalog must publish an image named like {pattern:?}, got {body}"
    );
    ids.into_iter().zip(created).collect()
}

/// The NEWEST build of the catalog whose name matches `pattern` and that the family still offers.
async fn current_build(router: &MultiServiceRouter, case: &str, pattern: &str) -> String {
    let offered = published_images(router, case, pattern, false).await;
    offered
        .into_iter()
        .max_by(|(_, left), (_, right)| left.cmp(right))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("case {case:?}: a family offers at least one build"))
}

/// The OLDEST build of the catalog whose name matches `pattern` and that the family has
/// DEPRECATED — the build a deprecation audit finds only by asking for deprecated images.
async fn deprecated_build(router: &MultiServiceRouter, case: &str, pattern: &str) -> String {
    let offered: BTreeSet<String> = published_images(router, case, pattern, false)
        .await
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    published_images(router, case, pattern, true)
        .await
        .into_iter()
        .filter(|(id, _)| !offered.contains(id))
        .min_by(|(_, left), (_, right)| left.cmp(right))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("case {case:?}: the catalog publishes a superseded build"))
}

/// Launch one instance from `image_id` and answer its id.
async fn launch(router: &MultiServiceRouter, case: &str, image_id: &str) -> String {
    let body = ec2_ok(
        router,
        case,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", INSTANCE_TYPE),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// Look again until the guest of `instance_id` can run a program at all.
async fn until_the_guest_is_up(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let up = {
            let state = ec2::state::service_state(engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
            store.instance_guest_is_up(instance_id)
        };
        if up {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `commands` in that instance's guest — the seam the agent inside a guest delivers a script
/// to — and answer the status it ended on with each of its streams.
fn in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    commands: &[&str],
) -> (i32, Vec<String>, Vec<String>) {
    let script: Vec<String> = commands.iter().map(|line| (*line).to_string()).collect();
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &script)
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    (run.status, run.output, run.errors)
}

/// The value the probe's `key` line carries.
fn marker(case: &str, output: &[String], key: &str) -> String {
    let prefix = format!("{key} ");
    output
        .iter()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .map(str::to_string)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {key} line, got {output:?}"))
}

/// Launch a machine from `image_id`, wait for its guest, and send it the probe.
async fn probe(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    image_id: &str,
) -> Probed {
    let instance = launch(router, case, image_id).await;
    until_the_guest_is_up(engine, case, &instance).await;
    let (_, output, errors) = in_guest(engine, case, &instance, PROBE);
    let advisories = marker(case, &output, "SEC-ADVISORIES");
    Probed {
        check_update_status: marker(case, &output, "CU-RC"),
        advisories: advisories.trim().parse().unwrap_or_else(|_| {
            panic!("case {case:?}: expected an advisory count, got {advisories:?} with {errors:?}")
        }),
        operating_system: marker(case, &output, "OS"),
    }
}

/// RULE: a host launched from a build its family has SUPERSEDED is behind by strictly more
/// security advisories than one launched from the family's current build, and its `check-update
/// --security` exits 100 — the status a patch scan branches on.
#[tokio::test]
async fn a_superseded_build_is_behind_the_current_one() {
    let case = "a deprecated Amazon Linux 2 build against the current one";
    let (router, engine) = emulator();
    let old_image = deprecated_build(&router, case, AL2_NAME_PATTERN).await;
    let new_image = current_build(&router, case, AL2_NAME_PATTERN).await;
    assert_ne!(
        old_image, new_image,
        "case {case:?}: the superseded build and the current one are two images"
    );
    let old = probe(&router, &engine, "the deprecated build", &old_image).await;
    let new = probe(&router, &engine, "the current build", &new_image).await;
    assert_eq!(
        old.check_update_status, UPDATES_AVAILABLE,
        "case {case:?}: the security check must report updates pending on the deprecated build, \
         got {old:?}"
    );
    assert!(
        old.advisories > 0,
        "case {case:?}: the deprecated build must carry a backlog, got {old:?}"
    );
    assert!(
        old.advisories > new.advisories,
        "case {case:?}: expected the deprecated build to be behind by more than the current one, \
         got {old:?} against {new:?}"
    );
    for (role, probed) in [("old", &old), ("new", &new)] {
        assert_eq!(
            probed.operating_system, "amzn-2",
            "case {case:?}: the {role} host runs Amazon Linux 2, got {probed:?}"
        );
    }
}

/// RULE: the exit status of `check-update` says exactly whether an update matching its filter is
/// available — so a guest whose distribution publishes advisory metadata through these managers
/// reports 100 with a non-empty backlog, and one whose distribution publishes none reports 0 with
/// nothing pending.
#[tokio::test]
async fn the_status_says_whether_any_update_is_available() {
    let (router, engine) = emulator();
    // (the case, the image the host is launched from, whether updates must be pending)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "the current Amazon Linux family",
            current_build(&router, "al2023", AL2023_NAME_PATTERN).await,
            true,
        ),
        (
            "a distribution that publishes no advisory metadata here",
            current_build(&router, "ubuntu", UBUNTU_NAME_PATTERN).await,
            false,
        ),
        (
            "an image this store holds no record of",
            UNKNOWN_IMAGE.to_string(),
            false,
        ),
    ];
    for (case, image_id, pending) in rows {
        let probed = probe(&router, &engine, case, &image_id).await;
        let expected = if pending {
            UPDATES_AVAILABLE
        } else {
            NO_UPDATES_AVAILABLE
        };
        assert_eq!(
            probed.check_update_status, expected,
            "case {case:?}: expected the security check to exit {expected}, got {probed:?}"
        );
        assert_eq!(
            probed.advisories > 0,
            pending,
            "case {case:?}: expected updates pending = {pending}, got {probed:?}"
        );
    }
}

/// RULE: applying the available updates leaves the guest holding the distribution's current
/// packages, so the security check that reported 100 before it reports 0 after it and the listing
/// enumerates nothing.
#[tokio::test]
async fn applying_the_updates_leaves_nothing_pending() {
    let case = "a deprecated build updated in place";
    let (router, engine) = emulator();
    let image = deprecated_build(&router, case, AL2_NAME_PATTERN).await;
    let instance = launch(&router, case, &image).await;
    until_the_guest_is_up(&engine, case, &instance).await;

    let (_, before, _) = in_guest(&engine, case, &instance, PROBE);
    assert_eq!(
        marker(case, &before, "CU-RC"),
        UPDATES_AVAILABLE,
        "case {case:?}: the deprecated build starts behind, got {before:?}"
    );

    let (status, applied, errors) = in_guest(&engine, case, &instance, &["yum -y update"]);
    assert_eq!(
        status, 0,
        "case {case:?}: applying the updates must succeed, got {status} with {errors:?}"
    );
    assert!(
        applied.iter().any(|line| line.starts_with("Updated: ")),
        "case {case:?}: the transaction must report what it installed, got {applied:?}"
    );

    let (_, after, _) = in_guest(&engine, case, &instance, PROBE);
    assert_eq!(
        marker(case, &after, "CU-RC"),
        NO_UPDATES_AVAILABLE,
        "case {case:?}: nothing is pending once the updates are applied, got {after:?}"
    );
    assert_eq!(
        marker(case, &after, "SEC-ADVISORIES"),
        "0",
        "case {case:?}: the listing enumerates nothing once the updates are applied, got {after:?}"
    );
    // ... and the machine still reports the distribution it runs.
    assert_eq!(
        marker(case, &after, "OS"),
        "amzn-2",
        "case {case:?}: the host still runs Amazon Linux 2, got {after:?}"
    );
}

/// RULE: the advisory LISTING enumerates the advisories themselves, each under the id its family
/// publishes it as and naming the package build it updates to, while `check-update` reports one
/// line per package — so a scanner reading either reads the same backlog two ways.
#[tokio::test]
async fn the_listing_enumerates_the_advisories_behind_the_pending_packages() {
    let case = "the advisory listing of a deprecated build";
    let (router, engine) = emulator();
    let image = deprecated_build(&router, case, AL2_NAME_PATTERN).await;
    let instance = launch(&router, case, &image).await;
    until_the_guest_is_up(&engine, case, &instance).await;

    let (_, listed, errors) = in_guest(
        &engine,
        case,
        &instance,
        &["yum -q updateinfo list security"],
    );
    assert!(
        !listed.is_empty(),
        "case {case:?}: the listing must enumerate the backlog, got {errors:?}"
    );
    for line in &listed {
        assert!(
            line.starts_with("ALAS2-") && line.contains("/Sec. ") && line.contains(".amzn2."),
            "case {case:?}: expected an Amazon Linux 2 advisory naming an amzn2 package build, \
             got {line:?}"
        );
    }

    let (status, pending, _) = in_guest(&engine, case, &instance, &["yum -q check-update"]);
    assert_eq!(
        status, 100,
        "case {case:?}: the check reports that updates are available, got {status}"
    );
    assert!(
        !pending.is_empty() && pending.len() < listed.len(),
        "case {case:?}: expected one line per pending package, fewer than the {} advisories that \
         published them, got {pending:?}",
        listed.len()
    );
    for line in &pending {
        assert!(
            line.contains(".x86_64 ") && line.contains(".amzn2 "),
            "case {case:?}: expected a package of this machine's architecture and family, got \
             {line:?}"
        );
    }

    // A filter the distribution publishes no advisory metadata for matches nothing, so the check
    // reports that no update is available for it.
    let (none, _, _) = in_guest(&engine, case, &instance, &["yum -q check-update --bugfix"]);
    assert_eq!(
        none, 0,
        "case {case:?}: a filter nothing is published for matches no update, got {none}"
    );
    // ... and a listing left to the owner of the SET of advisories reports them by severity.
    let (_, summary, _) = in_guest(&engine, case, &instance, &["yum -q updateinfo"]);
    assert!(
        summary
            .iter()
            .any(|line| line.contains("Security notice(s)")),
        "case {case:?}: the summary counts the notices, got {summary:?}"
    );
}
