// SPDX-License-Identifier: CC0-1.0

//! WHICH of a registration's resources each ARN-keyed call of this service resolves,
//! driven over the wire.
//!
//! The rule pinned here: the resource-permission calls resolve their target STRICTLY
//! NARROWER than the ARN-keyed tagging calls — a permission target is one of the SAP HANA
//! databases of this Region's registrations alone, while a tagging resource is any
//! resource a registration brought into being (its application, its components and its
//! databases) — so every ARN a registration gives rise to is a tagging resource, exactly
//! the databases among them are served by `PutResourcePermission`,
//! `GetResourcePermission` and `DeleteResourcePermission`, and every other one is refused
//! by all three with the modelled `ValidationException` (HTTP 400) stating that the ARN is
//! not a valid database ARN.
//!
//! The rows span what that rule generalises over: how many databases the registration
//! names (one, three), how it names them (through its `Credentials`, through its
//! `DatabaseArn` — which also spans the colon-segment branch of the modelled `Arn`
//! pattern), and how many components it describes (the one its own System ID describes,
//! declared ones beside it). The resource kinds are not a table the test writes: each
//! case enumerates the resources through the service's OWN reads — `GetApplication` for
//! the application's ARN, `ListComponents` and `ListDatabases` for the ARNs derived from
//! the registration — so a resource kind a registration stops or starts reporting is
//! covered by the same rows.
//!
//! Every call goes through `MultiServiceRouter::dispatch` (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the response serialization all run exactly as they do
//! in the emulator binary. Nothing reaches into `crate::state` directly: a grant is only
//! believed when a later `GetResourcePermission` reports it back, and a tag only when a
//! later `ListTagsForResource` does.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::application_lifecycle::{tag_pairs, valid_registration, Emulator, Reply};
use crate::resource_permissions::{
    assert_invalid_database_arn, assert_policy_grants, get, policy, put, registered_by_arn,
    COLON_SEGMENT_DATABASE_ARN, RESOURCE_ARN_MEMBER,
};
use crate::resource_tags::{list_tags, register, registration};
use crate::tag_resource::{pairs, tag};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::PERMISSION_ACTION_TYPE_VALUES;

/// The account every emulated ARN carries, from the core's single source of truth.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// How long a case may wait for the resources a registration's discovery brings into
/// being: generously longer than the span the clock owes that change, because what the
/// case waits for is the CONDITION and never a fixed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The Amazon EC2 instance a declared component of these rows runs on — the instance
/// `valid_registration` registers the application against, so no row names an instance
/// its registration did not.
const INSTANCE: &str = "i-0123456789abcdef0";

/// The source resource a row grants on its targets: a source is the counterparty a
/// restore is permitted for, so it need not be a resource of this service at all.
const SOURCE: &str = "arn:aws:s3:::sap-backint-bucket/restores";

/// One resource of a registration, as the service's own reads reported it.
#[derive(Debug)]
struct Resource {
    /// How an assertion names it: the call that reported the ARN and the id it carried.
    label: String,
    arn: String,
    /// Whether `ListDatabases` is what reported it — the one thing that decides whether
    /// it is a permission target, read off the service rather than off the ARN's text.
    is_database: bool,
}

/// One row: a registration, and the floors its enumeration must clear so a row that
/// stopped describing its resources cannot pass vacuously.
struct Case {
    label: &'static str,
    application_id: &'static str,
    registration: Value,
    min_components: usize,
    min_databases: usize,
}

/// A `RegisterApplication` body for a HANA application whose `ComponentsInfo` declares one
/// entry per `(ComponentType, Sid)` of `declared`.
fn registration_declaring(application_id: &str, declared: &[(&str, &str)]) -> Value {
    let mut body = valid_registration(application_id, "HANA");
    let members = body
        .as_object_mut()
        .expect("a registration body is a JSON object");
    let entries: Vec<Value> = declared
        .iter()
        .map(|(component_type, sid)| {
            json!({
                "ComponentType": component_type,
                "Sid": sid,
                "Ec2InstanceId": INSTANCE,
            })
        })
        .collect();
    members.insert("ComponentsInfo".to_string(), Value::Array(entries));
    body
}

/// The rows: the ways a registration names its databases and describes its components.
fn cases() -> Vec<Case> {
    vec![
        // One database, named through the registration's `Credentials`, and the single
        // component its own System ID describes: the smallest registration there is.
        Case {
            label: "a registration naming one database",
            application_id: "scope-one",
            registration: registration("scope-one", &[], Some(&["HDB"])),
            min_components: 1,
            min_databases: 1,
        },
        // Three databases on one registration, so the permission-served set is a set and
        // not one ARN.
        Case {
            label: "a registration naming three databases",
            application_id: "scope-many",
            registration: registration("scope-many", &[], Some(&["SYSTEMDB", "TNT1", "TNT2"])),
            min_components: 1,
            min_databases: 3,
        },
        // A database the registration names by `DatabaseArn`: its ARN is the one the
        // registration gave it, in the colon-segment branch of the modelled `Arn` pattern
        // and naming another service entirely, so what makes an ARN a permission target is
        // that a registration named it as a database and not how the ARN is spelled.
        Case {
            label: "a registration naming a database by ARN",
            application_id: "scope-by-arn",
            registration: registered_by_arn("scope-by-arn", COLON_SEGMENT_DATABASE_ARN),
            min_components: 1,
            min_databases: 1,
        },
        // Two declared components beside the one the registration's own System ID
        // describes: the component is the resource kind the permission calls refuse while
        // the tagging calls serve it.
        Case {
            label: "a registration declaring components beside its own",
            application_id: "scope-components",
            registration: registration_declaring("scope-components", &[("WD", "AS1"), ("WD", "ER1")]),
            min_components: 3,
            min_databases: 1,
        },
    ]
}

/// `DeleteResourcePermission` for `resource`, narrowing by nothing: the revocation of
/// every permission the target holds.
async fn revoke(emulator: &Emulator, resource: &str) -> Reply {
    let mut body = Map::new();
    body.insert("ResourceArn".to_string(), json!(resource));
    emulator
        .send("/delete-resource-permission", Value::Object(body))
        .await
}

/// The ARN `GetApplication` reports for `application_id`, asserting the read was served.
async fn application_arn(emulator: &Emulator, case: &str, application_id: &str) -> String {
    let reply = emulator
        .send("/get-application", json!({"ApplicationId": application_id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from GetApplication, got {reply:?}"
    );
    reply
        .member("Application")
        .and_then(|application| application.get("Arn"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Application Arn, got {reply:?}"))
        .to_string()
}

/// The `(id, ARN)` pairs a listing reported under `items`, reading the id from `id_member`.
fn listed(reply: &Reply, items: &str, id_member: &str) -> Vec<(String, String)> {
    reply
        .member(items)
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let read = |name: &str| {
                        entry
                            .get(name)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    };
                    (read(id_member), read("Arn"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every resource of `case`'s registration, as the service's own reads report them: the
/// application's own ARN, each component `ListComponents` reports and each database
/// `ListDatabases` reports.
///
/// Looks again until both listings have reached the floors the row states — the discovery
/// a registration runs is a change the clock owes it — and fails the case when a generous
/// deadline passes without them.
async fn resources_of(emulator: &Emulator, case: &Case) -> Vec<Resource> {
    let until = Instant::now() + SETTLE_DEADLINE;
    loop {
        let components = emulator
            .send(
                "/list-components",
                json!({"ApplicationId": case.application_id}),
            )
            .await;
        let databases = emulator
            .send(
                "/list-databases",
                json!({"ApplicationId": case.application_id}),
            )
            .await;
        let found_components = if components.status == 200 {
            listed(&components, "Components", "ComponentId")
        } else {
            Vec::new()
        };
        let found_databases = if databases.status == 200 {
            listed(&databases, "Databases", "DatabaseId")
        } else {
            Vec::new()
        };
        if found_components.len() >= case.min_components
            && found_databases.len() >= case.min_databases
        {
            let label = case.label;
            let mut resources = vec![Resource {
                label: format!("{label} / the application's own ARN"),
                arn: application_arn(emulator, label, case.application_id).await,
                is_database: false,
            }];
            resources.extend(found_components.into_iter().map(|(id, arn)| Resource {
                label: format!("{label} / the component {id}"),
                arn,
                is_database: false,
            }));
            resources.extend(found_databases.into_iter().map(|(id, arn)| Resource {
                label: format!("{label} / the database {id}"),
                arn,
                is_database: true,
            }));
            return resources;
        }
        assert!(
            Instant::now() < until,
            "case {:?}: expected at least {} component(s) and {} database(s), got \
             {found_components:?} and {found_databases:?}",
            case.label,
            case.min_components,
            case.min_databases
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The tag set `ListTagsForResource` reports for `arn`, asserting the read was served.
async fn tags_held(emulator: &Emulator, case: &str, arn: &str) -> BTreeMap<String, String> {
    let reply = list_tags(emulator, arn).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ListTagsForResource for {arn:?}, got {reply:?}"
    );
    tag_pairs(reply.member("tags"))
}

/// RULE: every resource a registration brings into being is a resource the ARN-keyed
/// TAGGING calls resolve, while only the SAP HANA DATABASES among them are targets the
/// resource-permission calls resolve — so a grant, a read and a revocation are served for
/// a database ARN and refused as an invalid database ARN for the application's own ARN and
/// for a component's, both of which the tagging calls still serve.
#[tokio::test]
async fn permission_targets_are_the_databases_among_a_registrations_resources() {
    let emulator = Emulator::new();
    let action = PERMISSION_ACTION_TYPE_VALUES[0];

    // Every row is registered first, so the discovery each registration runs is under way
    // for all of them at once rather than one row's wait after another's.
    let cases = cases();
    for case in &cases {
        register(&emulator, case.label, case.registration.clone()).await;
    }

    for case in &cases {
        let resources = resources_of(&emulator, case).await;

        let mut permission_targets: BTreeSet<String> = BTreeSet::new();
        let mut databases: BTreeSet<String> = BTreeSet::new();

        for resource in &resources {
            let label = &resource.label;
            let arn = &resource.arn;
            assert!(
                arn.starts_with("arn:"),
                "case {label:?}: expected the service to report an ARN, got {arn:?}"
            );
            if resource.is_database {
                databases.insert(arn.clone());
            }

            // The tagging half: every resource of the registration resolves, whatever
            // kind it is.
            let kind = if resource.is_database {
                "database"
            } else {
                "not-a-database"
            };
            let tags = pairs(&[("scope", kind)]);
            let tagged = tag(&emulator, arn, &tags).await;
            assert_eq!(
                tagged.status, 200,
                "case {label:?}: expected 200 from TagResource for {arn:?}, got {tagged:?}"
            );
            let held = tags_held(&emulator, label, arn).await;
            let expected: BTreeMap<String, String> = tags.iter().cloned().collect();
            assert_eq!(
                held, expected,
                "case {label:?}: expected the tag set {expected:?} for {arn:?}, got {held:?}"
            );

            // The permission half: served for a database, refused for everything else.
            let granted = put(&emulator, arn, action, SOURCE).await;
            if resource.is_database {
                let expected_sources: BTreeSet<String> = BTreeSet::from([SOURCE.to_string()]);
                assert_policy_grants(
                    &policy(&granted, label),
                    arn,
                    action,
                    &expected_sources,
                    label,
                );
                // The grant is observable by the read, which is what makes it a target
                // rather than an accepted request.
                let read = get(&emulator, arn, Some(action)).await;
                assert_policy_grants(&policy(&read, label), arn, action, &expected_sources, label);
                let revoked = revoke(&emulator, arn).await;
                assert_eq!(
                    revoked.status, 200,
                    "case {label:?}: expected 200 from DeleteResourcePermission, got {revoked:?}"
                );
                let read = get(&emulator, arn, None).await;
                assert_eq!(
                    read.status, 200,
                    "case {label:?}: expected 200 from GetResourcePermission, got {read:?}"
                );
                assert!(
                    read.member("Policy").is_none(),
                    "case {label:?}: a target whose grants were revoked carries no Policy, got \
                     {read:?}"
                );
                permission_targets.insert(arn.clone());
            } else {
                // The grant tags the input member its refusal is about; the read and the
                // revocation state the condition alone.
                assert_invalid_database_arn(&granted, Some(RESOURCE_ARN_MEMBER), arn, label);
                let read = get(&emulator, arn, Some(action)).await;
                assert_invalid_database_arn(&read, None, arn, label);
                let revoked = revoke(&emulator, arn).await;
                assert_invalid_database_arn(&revoked, None, arn, label);

                // The refusal is about the KIND of ARN the permission calls take, not
                // about the resource having stopped existing: the tagging calls still
                // report what is held on it.
                let held = tags_held(&emulator, label, arn).await;
                assert_eq!(
                    held, expected,
                    "case {label:?}: a permission refusal changes nothing the tagging calls \
                     report, expected {expected:?}, got {held:?}"
                );
            }
        }

        // The two halves are nested, not equal: the permission targets are exactly the
        // databases of the registration, and the registration has resources that are not.
        assert_eq!(
            permission_targets, databases,
            "case {:?}: expected the permission targets to be exactly the databases \
             {databases:?}, got {permission_targets:?}",
            case.label
        );
        assert!(
            resources.len() > databases.len(),
            "case {:?}: expected resources the permission calls refuse beside the databases \
             {databases:?}, got {resources:?}",
            case.label
        );
    }

    // The account the enumerated ARNs carry is the emulator's own, so the rows above
    // resolved resources of this account rather than ARNs a case spelled.
    let arn = application_arn(&emulator, "the first row", "scope-one").await;
    assert!(
        arn.contains(ACCOUNT),
        "case \"the first row\": expected an ARN of account {ACCOUNT}, got {arn:?}"
    );
}
