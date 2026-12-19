// SPDX-License-Identifier: CC0-1.0

//! A composition composes EVERY component its manifests describe, each in the
//! environment tier its OWN manifest declares.
//!
//! The rule under test: `ComposeEnvironments` "create[s] or update[s] a group of
//! environments that each run a separate component of a single application", and
//! the tier a component runs in is read out of that component's own manifest
//! (`EnvironmentTier`, `Name` and `Type`, with the members it leaves out filled in
//! from the model's defaults). The tier is therefore a property of the ONE
//! environment a manifest describes and never a precondition on the SET: a group
//! whose manifests span several tiers — a web server component beside a worker
//! component — is composed in full, one environment per version label, and each
//! composed environment becomes visible to `DescribeEnvironments` under the
//! application, carries the version label it was composed from and the tier its
//! manifest declared, and settles in `Ready` the way every launch of this service
//! does.
//!
//! The rows span what the composition is read from: how many manifests one call
//! carries, which tier each of them names (and whether it names one at all, which
//! is the defaulted tier), whether the tiers of the set agree, and whether a
//! manifest links to the other components of its group — so a linked pair across
//! two tiers is composed exactly as the single-tier pair beside it is.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader, the object-storage upload and the polls) is
//! `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest, reports, WORKER_TIER_TYPE,
};
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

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

/// The tier a manifest that declares none runs in: `EnvironmentTier$Name`'s own
/// default ("the default is `WebServer`") beside `Type`'s ("For Web server tier
/// — `Standard`").
const DEFAULTED_TIER: (&str, &str) = (
    eb::state::TIER_NAME_WEB_SERVER,
    eb::state::TIER_TYPE_STANDARD,
);

/// One manifest a row uploads: the version label whose source bundle carries it,
/// the `EnvironmentName` it declares (ending in the `+` the group completes), the
/// tier it declares — `None` for a manifest that declares none, which runs in the
/// tier that member defaults to — the links it declares, and the environment name
/// and tier the composition must then report for it.
struct ManifestRow {
    version_label: &'static str,
    manifest_name: &'static str,
    declared_tier: Option<(&'static str, &'static str)>,
    links: &'static [(&'static str, &'static str)],
    /// The name the group completes the manifest's own name into, written out
    /// rather than recomputed: what the row asserts is that an environment
    /// exists under exactly this name.
    composed: &'static str,
    /// `EnvironmentTier$Name` and `$Type` the composed environment must report.
    tier: (&'static str, &'static str),
}

/// One row: the manifests the call's labels resolve to, in the order the request
/// names them.
struct Row {
    case: &'static str,
    manifests: &'static [ManifestRow],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two components of the web server tier, one of them declaring no tier",
            manifests: &[
                ManifestRow {
                    version_label: "cgt-v-web-a",
                    manifest_name: "cgt-web-a+",
                    declared_tier: WEB_SERVER_TIER,
                    links: &[],
                    composed: "cgt-web-a-dev",
                    tier: (
                        eb::state::TIER_NAME_WEB_SERVER,
                        eb::state::TIER_TYPE_STANDARD,
                    ),
                },
                ManifestRow {
                    version_label: "cgt-v-web-b",
                    manifest_name: "cgt-web-b+",
                    declared_tier: None,
                    links: &[],
                    composed: "cgt-web-b-dev",
                    tier: DEFAULTED_TIER,
                },
            ],
        },
        Row {
            case: "two components of the worker tier",
            manifests: &[
                ManifestRow {
                    version_label: "cgt-v-work-a",
                    manifest_name: "cgt-work-a+",
                    declared_tier: WORKER_TIER,
                    links: &[],
                    composed: "cgt-work-a-dev",
                    tier: (eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE),
                },
                ManifestRow {
                    version_label: "cgt-v-work-b",
                    manifest_name: "cgt-work-b+",
                    declared_tier: WORKER_TIER,
                    links: &[],
                    composed: "cgt-work-b-dev",
                    tier: (eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE),
                },
            ],
        },
        Row {
            case: "one worker component on its own",
            manifests: &[ManifestRow {
                version_label: "cgt-v-solo",
                manifest_name: "cgt-solo+",
                declared_tier: WORKER_TIER,
                links: &[],
                composed: "cgt-solo-dev",
                tier: (eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE),
            }],
        },
        Row {
            // The same linked pair as the first row, ACROSS two tiers: the links
            // and the group are the same, and the set spanning both tiers
            // withholds nothing — each component runs in the tier its own
            // manifest declared.
            case: "a web server component linked to a worker component",
            manifests: &[
                ManifestRow {
                    version_label: "cgt-v-front",
                    manifest_name: "cgt-front+",
                    declared_tier: WEB_SERVER_TIER,
                    links: &[("WORKERQUEUE", "cgt-worker+")],
                    composed: "cgt-front-dev",
                    tier: (
                        eb::state::TIER_NAME_WEB_SERVER,
                        eb::state::TIER_TYPE_STANDARD,
                    ),
                },
                ManifestRow {
                    version_label: "cgt-v-worker",
                    manifest_name: "cgt-worker+",
                    declared_tier: WORKER_TIER,
                    links: &[],
                    composed: "cgt-worker-dev",
                    tier: (eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE),
                },
            ],
        },
        Row {
            case: "three components of which only the last runs in another tier",
            manifests: &[
                ManifestRow {
                    version_label: "cgt-v-one",
                    manifest_name: "cgt-one+",
                    declared_tier: WEB_SERVER_TIER,
                    links: &[],
                    composed: "cgt-one-dev",
                    tier: (
                        eb::state::TIER_NAME_WEB_SERVER,
                        eb::state::TIER_TYPE_STANDARD,
                    ),
                },
                ManifestRow {
                    version_label: "cgt-v-two",
                    manifest_name: "cgt-two+",
                    declared_tier: None,
                    links: &[],
                    composed: "cgt-two-dev",
                    tier: DEFAULTED_TIER,
                },
                ManifestRow {
                    version_label: "cgt-v-three",
                    manifest_name: "cgt-three+",
                    declared_tier: WORKER_TIER,
                    links: &[],
                    composed: "cgt-three-dev",
                    tier: (eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE),
                },
            ],
        },
    ]
}

/// RULE: every version label whose manifest describes an environment composes
/// one, in the tier that manifest declares, whether the call's manifests name one
/// tier or several.
#[tokio::test]
async fn every_component_is_composed_in_the_tier_its_own_manifest_declares() {
    // ONE emulator for the whole table: every row names its own environments, so
    // the last row also asserts the account holds every earlier row's.
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "the table's application").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let mut every_composed: Vec<String> = Vec::new();

    for row in rows() {
        let case = row.case;
        let mut labels: Vec<&str> = Vec::new();
        for component in row.manifests {
            given_version(
                &emulator,
                case,
                component.version_label,
                &[(
                    "env.yaml",
                    &manifest(
                        component.manifest_name,
                        Some(&stack),
                        component.declared_tier,
                        &[],
                        component.links,
                    ),
                )],
            )
            .await;
            labels.push(component.version_label);
        }

        let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
        assert_eq!(
            composed.status, 200,
            "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
            composed.status, composed.body
        );
        let expected_names: Vec<String> = row
            .manifests
            .iter()
            .map(|component| component.composed.to_string())
            .collect();
        let answered = composed_environment_names(&composed);
        assert_eq!(
            answered, expected_names,
            "case {case:?}: expected the composed environments {expected_names:?}, got \
             {answered:?} and body {}",
            composed.body
        );
        assert!(
            !reports(&composed.body, "NextToken"),
            "case {case:?}: every environment the call composed is in the one list, so no \
             continuation token may be reported, got body {}",
            composed.body
        );

        // Every composed environment is REAL: it settles in the status every
        // launch of this service settles in, and a read reports it under the
        // name its manifest asked for, carrying the version label it was
        // composed from and the tier that manifest declared.
        for component in row.manifests {
            wait_for_status(&emulator, case, component.composed, eb::state::STATUS_READY).await;
            every_composed.push(component.composed.to_string());
        }
        let (environments, described) = described_environments(&emulator, case).await;
        for component in row.manifests {
            let found = environments.iter().find(|environment| {
                environment.value("EnvironmentName") == Some(component.composed)
            });
            let found = found.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the read to report the composed {:?}, got body {}",
                    component.composed, described.body
                )
            });
            assert_eq!(
                found.value("VersionLabel"),
                Some(component.version_label),
                "case {case:?}: expected {:?} to carry the version label {:?} it was composed \
                 from, got {:?} and body {}",
                component.composed,
                component.version_label,
                found.value("VersionLabel"),
                described.body
            );
            assert_eq!(
                (found.value("Tier/Name"), found.value("Tier/Type")),
                (Some(component.tier.0), Some(component.tier.1)),
                "case {case:?}: expected {:?} to run in the tier {:?} its manifest declared, got \
                 {:?} and body {}",
                component.composed,
                component.tier,
                (found.value("Tier/Name"), found.value("Tier/Type")),
                described.body
            );
            assert_eq!(
                found.value("Status"),
                Some(eb::state::STATUS_READY),
                "case {case:?}: expected {:?} to be reported {:?}, got {:?} and body {}",
                component.composed,
                eb::state::STATUS_READY,
                found.value("Status"),
                described.body
            );
        }
    }

    // Every environment every row composed belongs to the one application, which
    // is what the group is: components of a single application.
    let (environments, described) =
        described_environments(&emulator, "the application's environments").await;
    let mut held: Vec<String> = environments
        .iter()
        .map(|environment| {
            environment
                .value("EnvironmentName")
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    held.sort();
    every_composed.sort();
    assert_eq!(
        held, every_composed,
        "case \"the application's environments\": expected {every_composed:?}, got {held:?} and \
         body {}",
        described.body
    );
}
