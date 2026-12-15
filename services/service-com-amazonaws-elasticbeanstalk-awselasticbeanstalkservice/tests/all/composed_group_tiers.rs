// SPDX-License-Identifier: CC0-1.0

//! A composition composes the group its manifests describe only while those
//! manifests all name ONE environment tier.
//!
//! The rule under test: `ComposeEnvironments` "create[s] or update[s] a group of
//! environments that each run a separate component of a single application", and
//! the group one call composes is the SET of environment manifests its version
//! labels resolve to. A set whose manifests all name one tier is composed — one
//! environment per label, as the `composed_environments` suite holds in place —
//! and a set that spans SEVERAL tiers, a web server component beside a worker
//! component, is composed in no part: the call is accepted with HTTP 200, answers
//! an empty list of environments, and no environment of it is created, so a
//! `DescribeEnvironments` taken afterwards reports none of the names its
//! manifests asked for. Recorded behaviour: the model constrains the shapes of
//! this operation, not its effect.
//!
//! The rows span what the decision is taken over: how many manifests one call
//! carries, which tier each of them names (and whether it names one at all),
//! whether the tiers of the set agree, and whether a manifest links to the other
//! components of its group — so a single-tier set of two linked components is
//! composed where the same pair across two tiers is not.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the object-storage upload) is `lifecycle`'s.

use crate::composed_environments::{
    composed_environment_names, compose, described_environments, given_application, given_version,
    manifest, reports, WORKER_TIER_TYPE,
};
use crate::harness::{Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The group every call below names, which completes the `+` the manifests'
/// names end in.
const GROUP_NAME: &str = "dev";

/// The web server tier and the worker tier, as a manifest's `EnvironmentTier`
/// declares them — the two tiers `EnvironmentTier$Name` documents ("For
/// Standard-mode EC2-based web server — `WebServer`", "For Standard-mode
/// EC2-based backend application with Amazon SQS — `Worker`").
const WEB_SERVER_TIER: Option<(&str, &str)> = Some((
    eb::state::TIER_NAME_WEB_SERVER,
    eb::state::TIER_TYPE_STANDARD,
));
/// See [`WEB_SERVER_TIER`].
const WORKER_TIER: Option<(&str, &str)> = Some((eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE));

/// One manifest a row uploads: the version label whose source bundle carries it,
/// the `EnvironmentName` it declares (ending in the `+` the group completes), the
/// tier it declares — `None` for a manifest that declares none, which runs in the
/// tier that member defaults to — and the links it declares.
type ManifestRow = (
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
    &'static [(&'static str, &'static str)],
);

/// One row: the manifests the call's labels resolve to, and the environments it
/// must compose out of them — empty for a set this operation composes no part of.
struct Row {
    case: &'static str,
    manifests: &'static [ManifestRow],
    composed: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two components of the web server tier, one of them declaring no tier",
            manifests: &[
                ("cgt-v-web-a", "cgt-web-a+", WEB_SERVER_TIER, &[]),
                ("cgt-v-web-b", "cgt-web-b+", None, &[]),
            ],
            composed: &["cgt-web-a-dev", "cgt-web-b-dev"],
        },
        Row {
            case: "two components of the worker tier",
            manifests: &[
                ("cgt-v-work-a", "cgt-work-a+", WORKER_TIER, &[]),
                ("cgt-v-work-b", "cgt-work-b+", WORKER_TIER, &[]),
            ],
            composed: &["cgt-work-a-dev", "cgt-work-b-dev"],
        },
        Row {
            case: "one worker component on its own",
            manifests: &[("cgt-v-solo", "cgt-solo+", WORKER_TIER, &[])],
            composed: &["cgt-solo-dev"],
        },
        Row {
            // The same linked pair as the first row, across two tiers: the links
            // and the group are the same, so what withdraws the composition is
            // the set spanning both tiers and nothing else.
            case: "a web server component linked to a worker component",
            manifests: &[
                (
                    "cgt-v-front",
                    "cgt-front+",
                    WEB_SERVER_TIER,
                    &[("WORKERQUEUE", "cgt-worker+")],
                ),
                ("cgt-v-worker", "cgt-worker+", WORKER_TIER, &[]),
            ],
            composed: &[],
        },
        Row {
            case: "three components of which only the last runs in another tier",
            manifests: &[
                ("cgt-v-one", "cgt-one+", WEB_SERVER_TIER, &[]),
                ("cgt-v-two", "cgt-two+", None, &[]),
                ("cgt-v-three", "cgt-three+", WORKER_TIER, &[]),
            ],
            composed: &[],
        },
    ]
}

/// The environment name a manifest asks for once the group has completed it.
fn requested_name(manifest_name: &str) -> String {
    eb::state::composed_environment_name(manifest_name, Some(GROUP_NAME))
}

/// RULE: a call whose manifests name one tier composes one environment per
/// manifest; a call whose manifests span several tiers composes none of them and
/// creates nothing.
#[tokio::test]
async fn a_group_is_composed_only_while_its_manifests_name_one_tier() {
    // ONE emulator for the whole table: every row names its own environments, so
    // a later row also asserts that no earlier row's withdrawn set ever appeared.
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "the table's application").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let mut withheld: Vec<String> = Vec::new();

    for row in rows() {
        let case = row.case;
        let mut labels: Vec<&str> = Vec::new();
        for (version_label, manifest_name, tier, links) in row.manifests {
            given_version(
                &emulator,
                case,
                version_label,
                &[(
                    "env.yaml",
                    &manifest(manifest_name, Some(&stack), *tier, &[], links),
                )],
            )
            .await;
            labels.push(version_label);
        }

        let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
        assert_eq!(
            composed.status, 200,
            "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
            composed.status, composed.body
        );
        let answered = composed_environment_names(&composed);
        assert_eq!(
            answered, row.composed,
            "case {case:?}: expected the composed environments {:?}, got {answered:?} and body {}",
            row.composed, composed.body
        );
        assert!(
            !reports(&composed.body, "NextToken"),
            "case {case:?}: every environment the call composed is in the one list, so no \
             continuation token may be reported, got body {}",
            composed.body
        );

        // What the call composed — and what it did not — is the STORED record: a
        // read reports every environment of a composed set and none of a
        // withdrawn one, this row's and every earlier row's alike.
        if row.composed.is_empty() {
            for (_, manifest_name, _, _) in row.manifests {
                withheld.push(requested_name(manifest_name));
            }
        }
        let (environments, described) = described_environments(&emulator, case).await;
        let held: Vec<String> = environments
            .iter()
            .map(|environment| {
                environment
                    .value("EnvironmentName")
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        for name in row.composed {
            assert!(
                held.iter().any(|named| named == name),
                "case {case:?}: expected the read to report the composed {name:?}, got {held:?} \
                 and body {}",
                described.body
            );
        }
        for name in &withheld {
            assert!(
                !held.iter().any(|named| named == name),
                "case {case:?}: no environment may exist under {name:?}, which nothing composed, \
                 got {held:?} and body {}",
                described.body
            );
        }
    }
}
