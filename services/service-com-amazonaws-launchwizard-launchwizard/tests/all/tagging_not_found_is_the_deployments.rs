// SPDX-License-Identifier: CC0-1.0

//! Cover for WHOSE not-found a resource-tagging call answers, driven over HTTP through
//! the same router the production emulator serves with.
//!
//! The rule under test: one KIND of missing resource has ONE answer however the caller
//! reached it, so a tagging call whose `resourceArn` resolves no deployment answers
//! exactly what a deployment READ of that same absent id answers — the same modelled
//! error shape, the same status and the same fixed message — because the resource the
//! ARN names IS that deployment. (Which shape that is, and that it is one the operation's
//! model declares, is the sibling `tagging_layer_not_found` suite's subject.)
//!
//! Every assertion runs over a TABLE whose rows differ along what the rule generalises
//! over: the operation making the call (all three tagging APIs, each with its own HTTP
//! method and protocol binding) and the FORM of the absent deployment id the ARN carries
//! (both hex cases, both extremes of the form, one that merely looks minted). What the
//! read answers is READ FROM THE SERVICE for each row rather than restated, so the two
//! answers cannot drift apart.

use serde_json::json;

use crate::deployment_update::error_message;
use crate::harness::Harness;
use crate::resource_tagging::{deployment_arn, deployment_to_tag, model};
use crate::tagging_layer_not_found::{
    absent_deployment_ids, assert_modelled_not_found, call, TAGGING_OPERATIONS,
};

#[tokio::test]
async fn a_tagging_call_answers_the_identity_a_deployment_read_answers() {
    let harness = Harness::new();
    let model = model();
    let live = deployment_to_tag(&harness, "tagging-not-found-identity").await;

    for (label, id) in absent_deployment_ids() {
        // What this service's own resource READ answers for the very same absent id, read
        // from the service rather than restated.
        let read = harness
            .call("/getDeployment", &json!({"deploymentId": id}))
            .await;
        let read_case = format!("GetDeployment with {label}");
        assert_modelled_not_found(&read_case, "GetDeployment", &model, &read, &id);
        let read_message = error_message(&read.body);

        let arn = deployment_arn(&id);
        for operation in TAGGING_OPERATIONS {
            let payload = vec![("Owner".to_string(), "team".to_string())];
            let reply = call(&harness, operation, &arn, &payload).await;
            let case = format!("{operation} with {label}");
            assert_modelled_not_found(&case, operation, &model, &reply, &id);
            // A client branches on the wire code and reads the message: both must say the
            // same thing about the same missing deployment whichever call reached it.
            assert_eq!(
                (
                    reply.status,
                    reply.error_code.as_deref(),
                    error_message(&reply.body).as_str()
                ),
                (
                    read.status,
                    read.error_code.as_deref(),
                    read_message.as_str()
                ),
                "case {case:?}: a tagging call must answer the deployment read's error \
                 identity, got body {} against {}",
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
