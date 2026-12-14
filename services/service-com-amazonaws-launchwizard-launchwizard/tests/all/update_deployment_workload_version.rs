// SPDX-License-Identifier: CC0-1.0

//! Which `workloadVersionName` an `UpdateDeployment` holds the catalogue to, driven over
//! HTTP through the same router the production emulator serves with (the harness in
//! `tests/all/harness.rs`).
//!
//! The rule under test: an update's version members name a version the catalogue HOLDS
//! for the deployment's workload and pattern — MEMBERSHIP in the version line that entry
//! publishes, not equality with its newest entry — so every version the catalogue's own
//! version reads serve is a version an update may name on EITHER member, and only a name
//! the published line does not hold is a resource that cannot be found.
//!
//! So, for every deployment pattern the catalogue holds and every version it publishes
//! for it:
//!
//! 1. the version is accepted on `workloadVersionName` and APPLIED — the deployment then
//!    deploys that workload version, while the pattern version the request did not name
//!    is left where it was;
//! 2. the same string on the sibling member (`deploymentPatternVersionName`) is never
//!    answered as a missing resource either: it is applied, or — for the version the
//!    deployment already deploys — refused as the update that moves no version, which is
//!    that member's own update-target rule (`tests/all/update_deployment_version_targets.rs`)
//!    and not a statement about what the catalogue holds;
//! 3. a well-formed version name the published line does NOT hold is refused with the
//!    modelled `ResourceNotFoundException` (HTTP 404) and the fixed workload message, and
//!    persists nothing.
//!
//! No workload, pattern, setting or version is written out here: each is read from what
//! the service itself reports. The absent rows of 3 are written by hand (a version the
//! catalogue does not publish cannot be read off it) and each is asserted to be outside
//! the published line.

use serde_json::{json, Map, Value};
use service_com_amazonaws_launchwizard_launchwizard::state::{
    service_state, DEPLOYMENT_PATTERN_VERSION_ALREADY_DEPLOYED_MESSAGE, WORKLOAD_NOT_FOUND_MESSAGE,
};

use crate::deployment_lifecycle::{create, get, poll_until_status};
use crate::deployment_update::{
    conforming_specifications, error_message, events, last_update_description,
    one_pattern_per_workload, pattern_data, update_body, with_member,
};
use crate::harness::Harness;
use crate::update_deployment_version_targets::published_versions;

/// The `DeploymentStatus` an accepted update reports, and the resting status a
/// deployment takes an update from. Both are members of the model's `DeploymentStatus`
/// enum.
const UPDATE_IN_PROGRESS: &str = "UPDATE_IN_PROGRESS";
/// See [`UPDATE_IN_PROGRESS`].
const AT_REST: &str = "COMPLETED";

/// The wire error code and HTTP status a catalogue lookup that finds nothing carries
/// (`ResourceNotFoundException`, `errorKind: client`, `httpError: 404`).
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";
/// See [`NOT_FOUND_CODE`].
const NOT_FOUND_STATUS: u16 = 404;

/// The wire error code and HTTP status the already-deployed refusal of rule 2 carries
/// (`ValidationException`, `errorKind: client`, `httpError: 400`).
const VALIDATION_CODE: &str = "ValidationException";
/// See [`VALIDATION_CODE`].
const VALIDATION_STATUS: u16 = 400;

/// The `deploymentPatternVersionName` a pattern currently deploys — the version a
/// deployment created against it starts on.
fn deployed_version(case: &str, data: &Value) -> String {
    data["deploymentPatternVersionName"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no deploymentPatternVersionName reported: {data}"))
        .to_string()
}

/// The versions a deployment is stored as deploying: its workload version and its
/// deployment pattern version.
///
/// No output shape in this model carries either (`DeploymentData` and
/// `DeploymentDataSummary` declare no version member), so the stored record is read
/// through the service's own state store — the same one every request reaches — while
/// everything a request DOES is still driven over the wire above.
fn stored_versions(harness: &Harness, case: &str, id: &str) -> (String, String) {
    let state = service_state(&**harness.engine()).expect("the service's own state store");
    let store = state.lock();
    let deployment = store
        .deployments
        .get(id)
        .unwrap_or_else(|| panic!("case {case:?}: the deployment must be stored"));
    (
        deployment.workload_version_name.clone(),
        deployment.pattern_version_name.clone(),
    )
}

/// One row of rules 1 and 2: a version the catalogue publishes, and one deployment per
/// version MEMBER the row names it on (an accepted update leaves its deployment
/// mid-update, which takes no further update, so a row that may be accepted needs a
/// deployment of its own).
struct VersionRow {
    case: String,
    version: String,
    /// The version the deployments of this row start on.
    deployed: String,
    /// The pattern's own schema filled in, so an answer is about the VERSION rather than
    /// about a setting.
    specifications: Map<String, Value>,
    on_workload_member: String,
    on_pattern_member: String,
}

#[tokio::test]
async fn every_version_the_catalogue_publishes_is_a_version_an_update_may_name() {
    let harness = Harness::new();
    // Every deployment is created FIRST and the create lifecycles are then polled out
    // together: an update is taken only by a deployment whose lifecycle is at rest.
    let mut rows: Vec<VersionRow> = Vec::new();
    for (index, (workload, pattern)) in one_pattern_per_workload(&harness)
        .await
        .into_iter()
        .enumerate()
    {
        let case = format!("{workload}/{pattern}");
        let data = pattern_data(&harness, &case, &workload, &pattern).await;
        let deployed = deployed_version(&case, &data);
        let published = published_versions(&harness, &case, &workload, &pattern).await;
        assert!(
            published.len() > 1,
            "case {case:?}: the pattern must publish more than one version for the rule to \
             range over, got {published:?}"
        );
        assert!(
            published.contains(&deployed),
            "case {case:?}: the version the pattern deploys must be one it publishes \
             {published:?}, got {deployed:?}"
        );
        for (row, version) in published.into_iter().enumerate() {
            // The catalogue demonstrably holds this version for this workload's pattern:
            // its own version read serves it.
            harness
                .ok(
                    &format!("{case}@{version} published"),
                    "/getDeploymentPatternVersion",
                    json!({
                        "workloadName": workload,
                        "deploymentPatternName": pattern,
                        "deploymentPatternVersionName": version,
                    }),
                )
                .await;
            rows.push(VersionRow {
                case: format!("{case}@{version}"),
                version,
                deployed: deployed.clone(),
                // Alternating sizes, so the rule is exercised over settings maps that
                // differ in how many of the pattern's fields they carry.
                specifications: conforming_specifications(&case, &data, row % 2 == 0),
                on_workload_member: create(
                    &harness,
                    &case,
                    &workload,
                    &pattern,
                    &format!("wv-{index}-{row}"),
                )
                .await,
                on_pattern_member: create(
                    &harness,
                    &case,
                    &workload,
                    &pattern,
                    &format!("pv-{index}-{row}"),
                )
                .await,
            });
        }
    }
    for row in &rows {
        for id in [&row.on_workload_member, &row.on_pattern_member] {
            poll_until_status(&harness, &row.case, id, AT_REST).await;
        }
    }

    for VersionRow {
        case,
        version,
        deployed,
        specifications,
        on_workload_member,
        on_pattern_member,
    } in rows
    {
        // RULE 1: the published version is accepted on `workloadVersionName` and the
        // deployment now deploys it, whichever entry of the line it is.
        let answered = harness
            .ok(
                &format!("{case}: on workloadVersionName"),
                "/updateDeployment",
                with_member(
                    &update_body(&on_workload_member, &specifications),
                    "workloadVersionName",
                    json!(version),
                ),
            )
            .await;
        assert_eq!(
            answered["deployment"]["status"].as_str(),
            Some(UPDATE_IN_PROGRESS),
            "case {case:?}: a version the catalogue holds must be applied, got {answered}"
        );
        let (stored_workload, stored_pattern) =
            stored_versions(&harness, &case, &on_workload_member);
        assert_eq!(
            stored_workload, version,
            "case {case:?}: the deployment must now deploy the workload version the update \
             named, got {stored_workload:?}"
        );
        assert_eq!(
            stored_pattern, deployed,
            "case {case:?}: the member the update did not name moves nothing, so the pattern \
             version must still be {deployed:?}, got {stored_pattern:?}"
        );
        // The move is observable to a caller through the event the update appended, which
        // is where the versions a deployment deploys surface.
        let described = last_update_description(&events(&harness, &case, &on_workload_member).await);
        assert!(
            described.contains(&format!("'{version}'")),
            "case {case:?}: the update event must name the version the deployment now \
             deploys, got {described:?}"
        );

        // RULE 2: the SAME string on the sibling member is judged by the same published
        // line — applied, or refused as the update that moves no version, but never
        // answered as a resource the catalogue cannot find.
        let reply = harness
            .call(
                "/updateDeployment",
                &with_member(
                    &update_body(&on_pattern_member, &specifications),
                    "deploymentPatternVersionName",
                    json!(version),
                ),
            )
            .await;
        let case = format!("{case}: on deploymentPatternVersionName");
        if version == deployed {
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (VALIDATION_STATUS, Some(VALIDATION_CODE)),
                "case {case:?}: the version the deployment already deploys moves no version \
                 and is refused as an input the service cannot satisfy, got {} with body {}",
                reply.status,
                reply.body
            );
            let message = error_message(&reply.body);
            assert_eq!(
                message, DEPLOYMENT_PATTERN_VERSION_ALREADY_DEPLOYED_MESSAGE,
                "case {case:?}: expected the fixed refusal of the already-deployed version, \
                 got {message:?}"
            );
        } else {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a published version the deployment does not deploy must be \
                 applied, got {} with body {}",
                reply.status, reply.body
            );
            let (_, stored_pattern) = stored_versions(&harness, &case, &on_pattern_member);
            assert_eq!(
                stored_pattern, version,
                "case {case:?}: the deployment must now deploy the pattern version the update \
                 named, got {stored_pattern:?}"
            );
        }
    }
}

/// The well-formed version names rule 3 drives, each asserted below to be one the
/// published line does not hold.
///
/// `WorkloadVersionName` is len 5..30 with pattern
/// `^(([A-Za-z0-9][a-zA-Z0-9-]*)|(\d+\.\d+\.\d+))$` (the member's target shape, from
/// `smithy_query(query="operation",operation="UpdateDeployment")`), so the rows span both
/// forms the pattern allows and each published length bound.
fn absent_versions() -> [(&'static str, String); 4] {
    [
        ("a dotted version", "7.7.7".to_string()),
        ("a dashed version", "no-such-version".to_string()),
        ("minimum length 5", "ab-cd".to_string()),
        ("maximum length 30", format!("v{}", "7".repeat(29))),
    ]
}

/// One row of rule 3: a deployment at rest, and the settings that keep the answer about
/// the VERSION. One deployment serves every absent version of a pattern, because a
/// refused update persists nothing and so leaves it at rest for the next row.
struct AbsentRow {
    case: String,
    id: String,
    published: Vec<String>,
    specifications: Map<String, Value>,
}

#[tokio::test]
async fn a_version_the_published_line_does_not_hold_is_refused_as_the_workload() {
    let harness = Harness::new();
    let mut rows: Vec<AbsentRow> = Vec::new();
    for (index, (workload, pattern)) in one_pattern_per_workload(&harness)
        .await
        .into_iter()
        .enumerate()
    {
        let case = format!("{workload}/{pattern}");
        let data = pattern_data(&harness, &case, &workload, &pattern).await;
        rows.push(AbsentRow {
            specifications: conforming_specifications(&case, &data, index % 2 == 0),
            published: published_versions(&harness, &case, &workload, &pattern).await,
            id: create(&harness, &case, &workload, &pattern, &format!("abs-{index}")).await,
            case,
        });
    }
    for row in &rows {
        poll_until_status(&harness, &row.case, &row.id, AT_REST).await;
    }

    for AbsentRow {
        case,
        id,
        published,
        specifications,
    } in rows
    {
        let before = get(&harness, &case, &id).await;
        let before_events = events(&harness, &case, &id).await;
        for (label, version) in absent_versions() {
            let case = format!("{case} {label}");
            assert!(
                !published.contains(&version),
                "case {case:?}: the row must name a version the catalogue does not publish \
                 {published:?}, got {version:?}"
            );
            let refused = harness
                .refused(
                    &case,
                    "/updateDeployment",
                    with_member(
                        &update_body(&id, &specifications),
                        "workloadVersionName",
                        json!(version),
                    ),
                    NOT_FOUND_STATUS,
                    NOT_FOUND_CODE,
                )
                .await;
            let message = error_message(&refused);
            assert_eq!(
                message, WORKLOAD_NOT_FOUND_MESSAGE,
                "case {case:?}: a lookup that finds nothing carries the fixed message of the \
                 kind of resource that is missing, got {message:?}"
            );
            assert!(
                !message.contains(version.as_str()),
                "case {case:?}: the message must not render the requested version, got \
                 {message:?}"
            );
            // Nothing moved: not the record a reader reports, not its event log, not the
            // versions the deployment is stored as deploying.
            let after = get(&harness, &case, &id).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused update must leave the record untouched, got {after}"
            );
            let after_events = events(&harness, &case, &id).await;
            assert_eq!(
                after_events, before_events,
                "case {case:?}: a refused update must append no event, got {after_events:?}"
            );
            let (stored_workload, _) = stored_versions(&harness, &case, &id);
            assert!(
                published.contains(&stored_workload),
                "case {case:?}: the deployment must still deploy a published workload version \
                 {published:?}, got {stored_workload:?}"
            );
        }
    }
}
