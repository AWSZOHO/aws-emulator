// SPDX-License-Identifier: CC0-1.0

//! What `UpdateGateway` answers when the gateway it is told to change is not there, driven end
//! to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: a `gateway` reference in one of the two forms the member documents that
//! resolves to no gateway of this account is refused by the UPDATE with the modelled
//! `GatewayNotFoundException` — "The specified gateway wasn't found. Check that the gateway name
//! or ARN is correct and that the gateway exists in your account and Region"
//! (`smithy_query(query="operation",operation="UpdateGateway")`, which declares it at HTTP 400)
//! — carrying the one sentence this surface words that class with: the fixed text, then the
//! reference the request carried. That is the ABSENCE of the gateway being answered, which is
//! what a create-if-absent or idempotent-update flow branches on, rather than the conflated
//! authorization refusal this surface publishes for the operations recorded answering one.
//!
//! The table spans the ways a WELL-FORMED reference resolves nothing — a name this account never
//! held, a name at the boundary of the name rule, a name whose gateway it held and deleted, and
//! each of the two in the ARN form — and the rows differ in the reference alone, so the sentence
//! is shown to carry whatever the request spelled. The contrast rows keep the refusals the
//! sibling operations are recorded answering for the same condition, so the class this suite
//! pins belongs to the operation rather than to the surface as a whole.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct, and the suite closes by showing the refused updates wrote nothing and that the
//! gateway the account DOES hold still takes an update.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{gateway_arn_of, ok, poll_until, refusal, service, string};
use crate::express_gateway_services::infrastructure_role;

/// The gateway this account holds throughout, and the one it creates and deletes so a reference
/// to a gateway whose lifecycle the account ENDED is in the table beside one it never held.
const HELD: &str = "edge";
const RETIRED: &str = "retired";

/// The modelled error the update answers for a gateway that is not there, at the status the
/// model declares for it.
const GATEWAY_NOT_FOUND: &str = "GatewayNotFoundException";

/// The refusal the sibling READ and DELETE of this surface are recorded answering for a
/// reference this account resolves nothing for: ONE sentence conflating "you may not" with
/// "there is none".
const ACCESS_DENIED: &str = "AccessDeniedException";
const REFERENCE_DENIED: &str = "You are not authorized to perform this operation on the \
                                specified gateway, or it does not exist.";

/// The sentence the update carries for a gateway that is not there: fixed text, then the
/// reference the request spelled.
fn not_found_message(reference: &str) -> String {
    format!("Gateway not found: {reference}")
}

/// Create one gateway with deletion protection off — so it can be deleted, and so a refused
/// update is the identifier's doing rather than a setting of the gateway's — and answer its ARN.
async fn create_gateway(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateGateway",
        json!({
            "name": name,
            "infrastructureRoleArn": infrastructure_role(),
            "deletionProtection": false,
            "configuration": { "hostSharedAlb": { "maxAlbCount": 4 } },
        }),
        case,
    )
    .await;
    gateway_arn_of(&created, name, case)
}

/// The references that are well formed and resolve no gateway: the ARN of the gateway the
/// account holds is read for its shape, so each ARN row differs from one that WOULD resolve only
/// in the gateway it names.
fn unresolved(held: &str, retired: &str) -> Vec<(String, String)> {
    // `RESOURCE_NAME_PATTERN`: up to 255 letters, numbers, underscores and hyphens, so a name of
    // exactly 255 is a name the account could hold a gateway under.
    let longest = "g".repeat(255);
    vec![
        (
            "a name this account never held".to_string(),
            "never-made".to_string(),
        ),
        (
            "a name at the length a name may carry".to_string(),
            longest.clone(),
        ),
        (
            "the name of a gateway this account deleted".to_string(),
            RETIRED.to_string(),
        ),
        (
            "an ARN whose gateway this account never held".to_string(),
            held.replace(&format!("gateway/{HELD}/"), "gateway/never-made/"),
        ),
        (
            "the ARN of a gateway this account deleted".to_string(),
            retired.to_string(),
        ),
    ]
}

#[tokio::test]
async fn an_update_of_a_gateway_that_is_not_there_is_refused_as_not_found() {
    let case = "a gateway the update cannot resolve";
    let router = service();
    let held = create_gateway(&router, HELD, case).await;
    let retired = create_gateway(&router, RETIRED, case).await;
    ok(
        &router,
        "DeleteGateway",
        json!({ "gateway": RETIRED }),
        case,
    )
    .await;

    for (row, reference) in unresolved(&held, &retired) {
        // The rows differ in the reference alone; what the update asks for is the same request
        // body throughout, carrying the role and the configuration an update names.
        let (code, message) = refusal(
            &router,
            "UpdateGateway",
            json!({
                "gateway": reference,
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": { "httpDesync": "defensive" } },
            }),
            &row,
        )
        .await;
        let expected = not_found_message(&reference);
        assert_eq!(
            (code.as_str(), message.as_str()),
            (GATEWAY_NOT_FOUND, expected.as_str()),
            "case {row:?}: expected the update of {reference:?} to be refused as a gateway that \
             is not there with {expected:?}, got {code} with {message:?}"
        );
    }

    // The same condition on the sibling operations keeps the refusal each is recorded answering,
    // so the class above belongs to the UPDATE rather than to every operation of this surface.
    for operation in ["DescribeGateway", "DeleteGateway"] {
        let row = format!("a gateway nothing holds on {operation}");
        let (code, message) = refusal(
            &router,
            operation,
            json!({ "gateway": "never-made" }),
            &row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (ACCESS_DENIED, REFERENCE_DENIED),
            "case {row:?}: expected the refusal this surface publishes for a gateway it will not \
             act on, got {code} with {message:?}"
        );
    }

    // Nothing the refused updates named was created, and the gateway the account DOES hold still
    // takes an update: the refusals are about the gateway the reference resolves and not about
    // the request's other members.
    for (row, reference) in unresolved(&held, &retired) {
        let (code, _message) = refusal(
            &router,
            "DescribeGateway",
            json!({ "gateway": reference }),
            &row,
        )
        .await;
        assert_eq!(
            code, ACCESS_DENIED,
            "case {row:?}: expected the refused update to have stored no gateway under \
             {reference:?}, got {code}"
        );
    }
    let answered = ok(
        &router,
        "UpdateGateway",
        json!({
            "gateway": held.clone(),
            "infrastructureRoleArn": infrastructure_role(),
            "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } },
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&answered, "gatewayArn", case),
        held,
        "case {case:?}: expected the held gateway to take the update, got {answered}"
    );

    // And the update it took was applied: the clock owes the terminal status, so this waits for
    // the member the update wrote to be reported rather than for a span.
    let settled = poll_until(
        case,
        "the gateway to report the update",
        || async {
            ok(
                &router,
                "DescribeGateway",
                json!({ "gateway": HELD }),
                case,
            )
            .await
        },
        |body| body["gateway"]["status"] == json!("UPDATE_COMPLETE"),
    )
    .await;
    assert_eq!(
        settled["gateway"]["configuration"]["hostSharedAlb"]["httpDesync"],
        json!("strictest"),
        "case {case:?}: expected the update to have been written, got {settled}"
    );
}
