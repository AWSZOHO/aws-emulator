// SPDX-License-Identifier: CC0-1.0

//! WHICH not-found class the domain data plane answers a request that addresses a TEMPLATE
//! the cluster does not hold, driven over the real wire path: a signed data-plane request
//! through the multi-service router into the mounted service.
//!
//! ONE rule:
//!
//! > a template is not an index — a request addressing a template the cluster holds no record
//! > of is answered HTTP 404 under the engine's resource-not-found class, at the top level and
//! > in the `root_cause` beside it, while the missing-INDEX class stays what a request
//! > addressing an absent index is answered with. `error.type` is the machine-readable half of
//! > an engine failure: a client that tells "this template is not registered" from "this index
//! > does not exist" branches on it, so the two conditions cannot share one class.
//!
//! The rows span what the rule generalises over: the template API addressed (the composable
//! `_index_template`, the legacy `_template` and the `_component_template` building blocks
//! they compose), the METHOD that addresses it (the read and the delete), and the name
//! addressed (a name nothing ever wrote, one of the shapes a template name takes, and one that
//! was written and then deleted — so the class does not depend on whether the cluster ever
//! held the name). Two further rows pin the class the rule leaves alone: an absent INDEX, read
//! and searched.
//!
//! The harness comes from [`super::domain_lifecycle`] and the data-plane request helper and
//! error reader from [`super::domain_rest_data_plane`]; this suite adds no second copy of
//! either.

use serde_json::{json, Value};

use super::domain_lifecycle::{Answer, Emulator};
use super::domain_rest_data_plane::{error_type, rest_prefixed};

/// The domain whose data plane every request below is addressed to.
const DOMAIN: &str = "template-class-domain";

/// The engine's error type for a resource it holds no record of — what every template API
/// answers for a template that is not registered.
const RESOURCE_NOT_FOUND: &str = "resource_not_found_exception";

/// The engine's error type for an INDEX the cluster does not hold, which the rule above leaves
/// exactly where it is.
const INDEX_NOT_FOUND: &str = "index_not_found_exception";

/// The template APIs this rule covers, and the reason each states for a name it holds no
/// template under.
#[derive(Debug, Clone, Copy)]
enum Api {
    /// `/_index_template/{name}`: the composable index template.
    Composable,
    /// `/_template/{name}`: the legacy index template.
    Legacy,
    /// `/_component_template/{name}`: the building block a composable template composes.
    Component,
}

impl Api {
    /// The path segment requests of this API are addressed under.
    fn segment(self) -> &'static str {
        match self {
            Self::Composable => "_index_template",
            Self::Legacy => "_template",
            Self::Component => "_component_template",
        }
    }

    /// The reason this API states for `name`, which it holds no template under.
    fn reason(self, name: &str) -> String {
        match self {
            Self::Composable | Self::Legacy => format!("index_template [{name}] missing"),
            Self::Component => format!("component template matching [{name}] not found"),
        }
    }

    /// The body that WRITES a template of this API, for a row that stores a name and removes
    /// it again.
    fn definition(self) -> Value {
        match self {
            Self::Composable | Self::Legacy => json!({
                "index_patterns": ["written-*"],
                "priority": 10,
                "template": { "settings": { "number_of_shards": 1 } },
            }),
            Self::Component => json!({
                "template": { "settings": { "number_of_shards": 1 } },
            }),
        }
    }
}

/// The APIs, in the order the rows below walk them.
const APIS: [Api; 3] = [Api::Composable, Api::Legacy, Api::Component];

/// The methods that ADDRESS one template by name, both of which answer the same class for a
/// name the cluster holds none under.
const METHODS: [&str; 2] = ["GET", "DELETE"];

/// The names no template is registered under, differing in the shapes a template name takes:
/// a word, a dashed and dated name, a dotted one and an underscored one.
const ABSENT_NAMES: [&str; 4] = ["nothing", "logs-2026-01-14", "app.events", "orders_archive"];

/// The name a row WRITES and then deletes, so the class is asserted for a name the cluster
/// once held too.
const REMOVED_NAME: &str = "written-and-removed";

/// `CreateDomain` for the one domain this suite addresses.
async fn given_domain(emulator: &Emulator) {
    let created = emulator
        .create(json!({
            "DomainName": DOMAIN,
            "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
            "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "case CreateDomain({DOMAIN:?}): expected 200, got {} with {:?}",
        created.status, created.body
    );
}

/// Assert `answer` is the engine's 404 of class `class`, with `reason` stated at the top level
/// and repeated in the one `root_cause` entry beside it.
fn assert_not_found(answer: &Answer, class: &str, reason: &str, case: &str) {
    assert_eq!(
        (answer.status, error_type(answer)),
        (404, class.to_string()),
        "case {case}: expected HTTP 404 of class {class}, got {} with {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.body["error"]["reason"].as_str(),
        Some(reason),
        "case {case}: expected the engine's reason, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["error"]["root_cause"],
        json!([{ "type": class, "reason": reason }]),
        "case {case}: expected the root cause to repeat the same class and reason, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["status"].as_u64(),
        Some(404),
        "case {case}: expected the envelope to carry its own status, got {:?}",
        answer.body
    );
}

/// RULE: every template API answers a name it holds no template under with the engine's
/// resource-not-found class, whichever method addressed it and whether or not the cluster ever
/// held that name.
#[tokio::test]
async fn a_template_the_cluster_does_not_hold_is_not_a_missing_index() {
    let emulator = Emulator::new();
    given_domain(&emulator).await;

    for api in APIS {
        let segment = api.segment();
        for method in METHODS {
            for name in ABSENT_NAMES {
                let case = format!("{method} /{segment}/{name}");
                let answer =
                    rest_prefixed(&emulator, DOMAIN, method, &format!("/{segment}/{name}"), None)
                        .await;
                assert_not_found(&answer, RESOURCE_NOT_FOUND, &api.reason(name), &case);
            }

            // A name the cluster DID hold: written, removed, and then addressed again. The
            // class is about the record the name resolves to now, so it is the same one.
            let written = rest_prefixed(
                &emulator,
                DOMAIN,
                "PUT",
                &format!("/{segment}/{REMOVED_NAME}"),
                Some(api.definition()),
            )
            .await;
            assert_eq!(
                written.status, 200,
                "case \"PUT /{segment}/{REMOVED_NAME}\": expected 200, got {} with {:?}",
                written.status, written.body
            );
            let removed = rest_prefixed(
                &emulator,
                DOMAIN,
                "DELETE",
                &format!("/{segment}/{REMOVED_NAME}"),
                None,
            )
            .await;
            assert_eq!(
                removed.status, 200,
                "case \"DELETE /{segment}/{REMOVED_NAME}\": expected 200, got {} with {:?}",
                removed.status, removed.body
            );
            let case = format!("{method} /{segment}/{REMOVED_NAME} after its removal");
            let answer = rest_prefixed(
                &emulator,
                DOMAIN,
                method,
                &format!("/{segment}/{REMOVED_NAME}"),
                None,
            )
            .await;
            assert_not_found(
                &answer,
                RESOURCE_NOT_FOUND,
                &api.reason(REMOVED_NAME),
                &case,
            );
        }
    }
}

/// RULE (the other half): an absent INDEX keeps the missing-index class, so the two conditions
/// stay distinguishable by `error.type` alone.
#[tokio::test]
async fn an_index_the_cluster_does_not_hold_keeps_the_missing_index_class() {
    let emulator = Emulator::new();
    given_domain(&emulator).await;

    for name in ABSENT_NAMES {
        for (case, method, path, body) in [
            (
                format!("GET /{name}"),
                "GET",
                format!("/{name}"),
                None::<Value>,
            ),
            (
                format!("POST /{name}/_search"),
                "POST",
                format!("/{name}/_search"),
                Some(json!({ "query": { "match_all": {} } })),
            ),
        ] {
            let answer = rest_prefixed(&emulator, DOMAIN, method, &path, body).await;
            assert_eq!(
                (answer.status, error_type(&answer)),
                (404, INDEX_NOT_FOUND.to_string()),
                "case {case}: expected the missing-index class, got {} with {:?}",
                answer.status,
                answer.body
            );
        }
    }
}
