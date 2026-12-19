// SPDX-License-Identifier: CC0-1.0

//! Cover for WHOSE not-found a resource-tagging call answers, driven over HTTP through
//! the same router the production emulator serves with.
//!
//! The rule under test: the answer belongs to the SURFACE that served the call, not to the
//! kind of resource that is missing. A deployment READ of an absent id answers this
//! service's own modelled `ResourceNotFoundException` and its fixed deployment sentence; a
//! tagging call whose `resourceArn` names that very same absent deployment is served by
//! the shared tagging layer in front of the service, so it answers that layer's own
//! `NotFoundException` and its fixed sentence about "the resource" — both at HTTP 404, and
//! neither echoing the id. (That the tagging answer is identical across the three
//! operations and the payloads they carry is the sibling `tagging_layer_not_found` suite's
//! subject.)
//!
//! Every assertion runs over a TABLE whose rows differ along what the rule generalises
//! over: the operation making the call (all three tagging APIs, each with its own HTTP
//! method and protocol binding) and the FORM of the absent deployment id the ARN carries
//! (both hex cases, both extremes of the form, one that merely looks minted). What the
//! read answers is READ FROM THE SERVICE for each row rather than restated, so a row
//! cannot agree with a constant that is wrong.

use serde_json::json;

use crate::deployment_update::error_message;
use crate::harness::Harness;
use crate::resource_tagging::{deployment_arn, deployment_to_tag, model};
use crate::tagging_error_shapes::declared_errors;
use crate::tagging_layer_not_found::{
    absent_deployment_ids, assert_tagging_not_found, call, TAGGING_OPERATIONS,
};

/// The error shape this service's own resource reads answer an absent deployment through.
const MODELLED_NOT_FOUND: &str = "ResourceNotFoundException";

/// The fixed sentence those reads carry, written out here rather than imported.
const DEPLOYMENT_NOT_FOUND: &str = "The specified deployment does not exist.";

#[tokio::test]
async fn a_tagging_call_answers_the_tagging_layer_and_a_read_answers_the_service() {
    let harness = Harness::new();
    let model = model();
    let live = deployment_to_tag(&harness, "tagging-not-found-identity").await;
    let read_declared = declared_errors(&model, "GetDeployment");
    let read_status = *read_declared
        .get(MODELLED_NOT_FOUND)
        .unwrap_or_else(|| panic!("the model declares {MODELLED_NOT_FOUND} on GetDeployment"));

    for (label, id) in absent_deployment_ids() {
        // What this service's own resource READ answers for the very same absent id, read
        // from the service rather than restated.
        let read = harness
            .call("/getDeployment", &json!({"deploymentId": id}))
            .await;
        let read_case = format!("GetDeployment with {label}");
        let read_message = error_message(&read.body);
        assert_eq!(
            (
                read.status,
                read.error_code.as_deref(),
                read_message.as_str()
            ),
            (read_status, Some(MODELLED_NOT_FOUND), DEPLOYMENT_NOT_FOUND),
            "case {read_case:?}: expected the modelled HTTP {read_status} \
             {MODELLED_NOT_FOUND} {DEPLOYMENT_NOT_FOUND:?}, got body {}",
            read.body
        );

        let arn = deployment_arn(&id);
        for operation in TAGGING_OPERATIONS {
            let payload = vec![("Owner".to_string(), "team".to_string())];
            let reply = call(&harness, operation, &arn, &payload).await;
            let case = format!("{operation} with {label}");
            assert_tagging_not_found(&case, &reply, &id);
            // Both surfaces report the absence at the same STATUS — a client's retry
            // classification is the same — and tell it apart by the code and the sentence.
            assert_eq!(
                reply.status, read.status,
                "case {case:?}: both surfaces report an absence at the read's status, got {} \
                 against {}",
                reply.status, read.status
            );
            assert_ne!(
                (reply.error_code.as_deref(), error_message(&reply.body)),
                (read.error_code.as_deref(), read_message.clone()),
                "case {case:?}: the tagging layer words the absence its own way, got body {} \
                 against {}",
                reply.body,
                read.body
            );
        }
    }

    // None of those refusals wrote anything: the store still holds the one deployment it
    // was given.
    let listed = harness
        .ok("after the refusals", "/listDeployments", json!({}))
        .await;
    let deployments = listed["deployments"]
        .as_array()
        .unwrap_or_else(|| panic!("ListDeployments must report a deployments list: {listed}"));
    assert_eq!(
        deployments.len(),
        1,
        "a refused tagging call must create nothing, got {listed}"
    );
    assert_eq!(
        deployments[0]["id"],
        json!(live),
        "the one stored deployment must still be the one created, got {listed}"
    );
}
