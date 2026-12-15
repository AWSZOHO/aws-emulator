// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the CENSUS of the missing-hypervisor refusal: which operations of
//! this service answer it, and which resolve a hypervisor ARN and answer something else.
//!
//! The rule under test: this service answers the modelled `ResourceNotFoundException` at
//! HTTP 400 with `ErrorCode` `HypervisorNotFound` for an ARN of this endpoint that names no
//! hypervisor it holds in every operation the record is the SUBJECT of — the ones that
//! resolve the ARN in order to read, write or act on the record — and in no other. An
//! operation that resolves such an ARN for something ELSE settles that something else
//! first, never asks the store whether it holds a record, and so answers the refusal
//! nowhere: `StartVirtualMachinesMetadataSync` resolves its `HypervisorArn` only to ask the
//! sync's own precondition, decided ahead of any existence lookup, so an ARN naming nothing
//! takes the same `AccessDeniedException` / `MappingsNotConfigured` a held record with no
//! mappings takes; and `ListVirtualMachines`'s `HypervisorArn` only narrows the page, so an
//! in-scope ARN naming nothing selects no machine and the listing answers an empty page.
//!
//! The sibling `missing_hypervisor_is_named_two_ways` suite spans the MEMBERS that name a
//! hypervisor the refusal answers for; this suite spans the whole set of operations that
//! resolve a hypervisor ARN at all, so the two carve-outs are pinned against the census
//! rather than left to a reader of one handler.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, so what is asserted is the wire behaviour.
//!
//! The table below spans the class the rule generalises over: every operation of this
//! service that resolves a hypervisor ARN, crossed with ARNs that name no record in
//! different ways — never imported, imported and deleted, and never imported in each of the
//! other two partitions the modelled `ServerArn` pattern accepts.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::gateway_lifecycle::{build_engine, build_router, call, create, Reply};
use crate::gateway_server_association::arn_of;
use crate::hypervisor_configuration_test::{message_of, store_snapshot};
use crate::hypervisor_property_mappings::{
    expected_mappings, hypervisor_arn_in, import, mapping,
};
use crate::metadata_sync_over_the_wire::{associate_gateway, put_mappings, role_arn, start_sync};
use crate::metadata_sync_requires_property_mappings::listed_arns;

/// What one answer said, reduced to the parts a client branches on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answer {
    status: u16,
    /// The awsJson error discriminator, namespace stripped.
    shape: Option<String>,
    /// The `ErrorCode` member of the modelled error shape.
    error_code: Option<String>,
    message: String,
}

fn answer_of(reply: &Reply) -> Answer {
    Answer {
        status: reply.status,
        shape: reply.code.clone(),
        error_code: reply.str_at("/ErrorCode").map(str::to_string),
        message: message_of(reply),
    }
}

/// The refusal this service states for a hypervisor it holds no record of. Written out here
/// rather than read off the crate, so what is asserted does not depend on the code under
/// test.
fn missing_hypervisor() -> Answer {
    Answer {
        status: 400,
        shape: Some("ResourceNotFoundException".to_string()),
        error_code: Some("HypervisorNotFound".to_string()),
        message: "The hypervisor is not found.".to_string(),
    }
}

/// The refusal a metadata sync states for a `HypervisorArn` this service holds no property
/// mappings under — the sync's own precondition, which is why it says nothing about whether
/// the ARN names a record. Written out rather than read off the crate.
fn mappings_not_configured() -> Answer {
    Answer {
        status: 400,
        shape: Some("AccessDeniedException".to_string()),
        error_code: Some("MappingsNotConfigured".to_string()),
        message: "HypervisorPropertyMappings is not configured for the Hypervisor".to_string(),
    }
}

/// What the request carrying a hypervisor ARN asked the service to do with the record:
/// act on it, or something the record is only a parameter of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resolves {
    /// The record is the SUBJECT of the call, so an ARN naming none is the missing
    /// hypervisor.
    Subject,
    /// The ARN is resolved only to ask the sync's precondition.
    SyncPrecondition,
    /// The ARN only narrows a listing.
    ListingFilter,
}

/// One request that resolves a hypervisor ARN, and what that ARN is resolved FOR.
struct Route {
    case: String,
    operation: &'static str,
    resolves: Resolves,
    body: Value,
}

/// Every operation of this service that resolves a hypervisor ARN, driven with `arn`.
///
/// `live_gateway` is a gateway this store really holds, so a request carrying a gateway
/// beside the hypervisor is never refused for its gateway end.
fn routes(case: &str, arn: &str, live_gateway: &str) -> Vec<Route> {
    let route = |operation: &'static str, resolves: Resolves, body: Value| Route {
        case: format!("{case}, resolved by {operation}"),
        operation,
        resolves,
        body,
    };
    vec![
        route(
            "GetHypervisor",
            Resolves::Subject,
            json!({ "HypervisorArn": arn }),
        ),
        route(
            "UpdateHypervisor",
            Resolves::Subject,
            json!({ "HypervisorArn": arn, "Name": "renamed" }),
        ),
        route(
            "DeleteHypervisor",
            Resolves::Subject,
            json!({ "HypervisorArn": arn }),
        ),
        route(
            "GetHypervisorPropertyMappings",
            Resolves::Subject,
            json!({ "HypervisorArn": arn }),
        ),
        route(
            "PutHypervisorPropertyMappings",
            Resolves::Subject,
            json!({
                "HypervisorArn": arn,
                "IamRoleArn": role_arn("aws", "backup-gateway-census"),
                "VmwareToAwsTagMappings": expected_mappings(&[mapping(
                    "department",
                    "finance",
                    "Department",
                    "Finance",
                )]),
            }),
        ),
        route(
            "AssociateGatewayToServer",
            Resolves::Subject,
            json!({ "GatewayArn": live_gateway, "ServerArn": arn }),
        ),
        route(
            "TagResource",
            Resolves::Subject,
            json!({ "ResourceARN": arn, "Tags": [{ "Key": "env", "Value": "test" }] }),
        ),
        route(
            "ListTagsForResource",
            Resolves::Subject,
            json!({ "ResourceArn": arn }),
        ),
        route(
            "UntagResource",
            Resolves::Subject,
            json!({ "ResourceARN": arn, "TagKeys": ["env"] }),
        ),
        route(
            "StartVirtualMachinesMetadataSync",
            Resolves::SyncPrecondition,
            json!({ "HypervisorArn": arn }),
        ),
        route(
            "ListVirtualMachines",
            Resolves::ListingFilter,
            json!({ "HypervisorArn": arn }),
        ),
    ]
}

/// RULE: an ARN of this endpoint naming no hypervisor takes the missing-hypervisor refusal
/// in every operation the record is the subject of, and takes that operation's own answer —
/// never the missing-hypervisor one — in the two that resolve the ARN for something else;
/// and no such call writes anything.
#[tokio::test]
async fn only_the_operations_the_record_is_the_subject_of_answer_a_missing_hypervisor() {
    let engine = build_engine();
    let router = build_router(&engine);

    // A gateway this store really holds, so the operations that carry one beside the
    // hypervisor are judged on their hypervisor end.
    let live_gateway = create(&router, "gw-subject-census").await;

    // A hypervisor this service really minted and then deleted: its ARN was served here, so
    // no answer below can be about the shape of what the request carried.
    let deleted = import(&router, "hv-subject-census-deleted", "198.51.100.71").await;
    let removed = call(
        &router,
        "DeleteHypervisor",
        &json!({ "HypervisorArn": deleted.clone() }),
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "DeleteHypervisor must answer 200 before its ARN is reused as a missing one, got {} {:?}",
        removed.status, removed.body
    );

    let missing: Vec<(String, String)> = vec![
        (
            "a hypervisor that was never imported".to_string(),
            arn_of("hypervisor", "hype-4d4d4d4d"),
        ),
        (
            "a hypervisor that was imported and deleted".to_string(),
            deleted,
        ),
        (
            "a never-imported ARN in the aws-cn partition".to_string(),
            hypervisor_arn_in("aws-cn", "hype-4d4d4d4e"),
        ),
        (
            "a never-imported ARN in the aws-us-gov partition".to_string(),
            hypervisor_arn_in("aws-us-gov", "hype-4d4d4d4f"),
        ),
    ];

    let before = store_snapshot(&engine);
    let mut subjects: BTreeSet<&'static str> = BTreeSet::new();
    let mut carve_outs: BTreeSet<&'static str> = BTreeSet::new();
    for (case, arn) in &missing {
        for Route {
            case,
            operation,
            resolves,
            body,
        } in routes(case, arn, &live_gateway)
        {
            match resolves {
                Resolves::ListingFilter => {
                    // The filter resolves the ARN only to narrow the page, so an ARN naming
                    // no record selects no machine: a served listing, not a refusal.
                    assert_eq!(
                        listed_arns(&router, Some(arn)).await,
                        (200, Vec::new()),
                        "case {case:?}: a filter naming no record must select no machine"
                    );
                    carve_outs.insert(operation);
                }
                Resolves::Subject | Resolves::SyncPrecondition => {
                    let expected = if resolves == Resolves::Subject {
                        missing_hypervisor()
                    } else {
                        mappings_not_configured()
                    };
                    let reply = call(&router, operation, &body).await;
                    let answer = answer_of(&reply);
                    assert_eq!(
                        answer, expected,
                        "case {case:?}: must answer {expected:?}, got {answer:?}"
                    );
                    assert!(
                        !answer.message.contains(arn.as_str()),
                        "case {case:?}: the answer must not echo the ARN the request carried, \
                         got {answer:?}"
                    );
                    if resolves == Resolves::Subject {
                        subjects.insert(operation);
                    } else {
                        carve_outs.insert(operation);
                    }
                }
            }
        }
    }

    // The census itself: every operation of this service that resolves a hypervisor ARN is
    // driven above, so an operation moving from one side of the rule to the other fails here
    // even if its own row were updated with it.
    assert_eq!(
        subjects,
        BTreeSet::from([
            "AssociateGatewayToServer",
            "DeleteHypervisor",
            "GetHypervisor",
            "GetHypervisorPropertyMappings",
            "ListTagsForResource",
            "PutHypervisorPropertyMappings",
            "TagResource",
            "UntagResource",
            "UpdateHypervisor",
        ]),
        "every operation the hypervisor record is the subject of must be driven, got \
         {subjects:?}"
    );
    assert_eq!(
        carve_outs,
        BTreeSet::from(["ListVirtualMachines", "StartVirtualMachinesMetadataSync"]),
        "every operation that resolves a hypervisor ARN for something else must be driven, \
         got {carve_outs:?}"
    );
    assert_eq!(
        store_snapshot(&engine),
        before,
        "no call about a hypervisor this service does not hold may change what a later caller \
         sees"
    );
}

/// RULE (the carve-out half): neither operation that resolves a hypervisor ARN for
/// something else answers the missing-hypervisor refusal, whether the store holds the record
/// or not — the sync answers its precondition identically for a held record with no mappings
/// and for an ARN naming nothing, and the listing answers an empty page for both — while the
/// operations the record is the subject of tell the two apart at the very same instant.
#[tokio::test]
async fn the_carve_outs_answer_the_same_whether_the_record_is_there_or_not() {
    let engine = build_engine();
    let router = build_router(&engine);

    // A record this service really holds, with no property mappings put on it, and an ARN it
    // holds nothing under: the pair the carve-outs must not tell apart.
    let held = import(&router, "hv-carve-out-held", "198.51.100.72").await;
    let nothing = arn_of("hypervisor", "hype-5e5e5e5e");

    // The store really does tell them apart, so the answers below are the operations' own
    // and not an accident of an empty store.
    let read_held = call(&router, "GetHypervisor", &json!({ "HypervisorArn": held })).await;
    assert_eq!(
        (read_held.status, read_held.str_at("/Hypervisor/HypervisorArn")),
        (200, Some(held.as_str())),
        "the held record must read back, got {} {:?}",
        read_held.status,
        read_held.body
    );
    let read_nothing = call(
        &router,
        "GetHypervisor",
        &json!({ "HypervisorArn": nothing }),
    )
    .await;
    assert_eq!(
        answer_of(&read_nothing),
        missing_hypervisor(),
        "the ARN naming nothing must be the missing hypervisor to an operation it is the \
         subject of, got {:?}",
        read_nothing.body
    );

    // The sync's precondition is the same answer for both, so it reveals neither.
    let synced_held = start_sync(&router, &held).await;
    let synced_nothing = start_sync(&router, &nothing).await;
    for (case, reply) in [("a held record", &synced_held), ("no record", &synced_nothing)] {
        let answer = answer_of(reply);
        assert_eq!(
            answer,
            mappings_not_configured(),
            "case {case:?}: the sync must answer its own precondition, got {answer:?}"
        );
        assert_ne!(
            answer,
            missing_hypervisor(),
            "case {case:?}: the sync must never answer the missing hypervisor"
        );
    }
    assert_eq!(
        answer_of(&synced_held),
        answer_of(&synced_nothing),
        "the sync must answer a held record with no mappings and an ARN naming nothing \
         alike"
    );

    // ... and so is the listing's empty page.
    for (case, arn) in [("a held record", &held), ("no record", &nothing)] {
        assert_eq!(
            listed_arns(&router, Some(arn)).await,
            (200, Vec::new()),
            "case {case:?}: a hypervisor with no synced inventory must list no machine"
        );
    }

    // The precondition is what the sync is about: putting the mappings the appliance applies
    // turns that refusal into a served sync, for the record the store holds.
    associate_gateway(&router, "gw-carve-out-held", &held).await;
    put_mappings(
        &router,
        &held,
        &role_arn("aws", "carve-out-held"),
        &[mapping("tier", "gold", "Tier", "Gold")],
    )
    .await;
    let started = start_sync(&router, &held).await;
    assert_eq!(
        (started.status, started.str_at("/HypervisorArn")),
        (200, Some(held.as_str())),
        "case \"mappings put\": the sync must answer 200 with the record's own ARN, got {} {:?}",
        started.status,
        started.body
    );

    // The ARN naming nothing is still refused the same way: a sync of another record wrote
    // nothing it could resolve to.
    let after = start_sync(&router, &nothing).await;
    assert_eq!(
        answer_of(&after),
        mappings_not_configured(),
        "case \"no record, after another sync\": the precondition must still be the answer, \
         got {:?}",
        after.body
    );
}
