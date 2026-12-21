// SPDX-License-Identifier: CC0-1.0

//! A `gateway` FILTER that names no gateway of the account, driven end to end over the shared
//! wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: every operation of the gateway surface that takes a `gateway`
//! reference reads it as one of the two forms the member documents. A NAME names one gateway
//! only once this account has resolved it, so a listing FILTERED by a name this account holds no
//! gateway under is refused for it rather than answering as a gateway that holds nothing. A
//! listing READS, so WHICH refusal it answers is the ONE this surface publishes for a gateway it
//! will not act on — the same sentence a read, an update and a delete of such a reference earn,
//! which says no more to a caller that may not see a gateway than to one naming a gateway that is
//! not there — whether this account never held the gateway or held it and deleted it, and whether
//! or not the listing's own model declares `GatewayNotFoundException` (`ListGatewayRoutes` does,
//! `ListGatewayClusterAssociations` does not:
//! `smithy_query(query="operation",operation="ListGatewayClusterAssociations,ListGatewayRoutes")`).
//! An ARN
//! resolves nothing: it already identifies one gateway of one account and Region, so a listing
//! filtered by one reports the resources it selects — none, where the account holds no such
//! gateway.
//!
//! The rows span the ways a reference resolves nothing — a name no gateway was created under,
//! the name of a gateway this account DELETED, and, on the serving side, either ARN form of a
//! gateway the account does not hold — beside the control rows that name the gateway the account
//! does hold, by either form, and are answered.
//!
//! The docs the rows are read off:
//!
//! * `ListGatewayClusterAssociations`: "Returns a list of the associations between gateways and
//!   clusters. You can filter the results by gateway, cluster, and status."
//! * `ListGatewayClusterAssociations$gateway`: "The name or Amazon Resource Name (ARN) of a
//!   gateway to filter the results by."
//! * `AccessDeniedException`: "You don't have authorization to perform the requested action."
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the
//! state struct and a response that is not computed from persisted state cannot pass.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, gateway_arn_of, list, ok, refusal, service, string};
use crate::express_gateway_services::infrastructure_role;

/// The cluster the association under test is with.
const CLUSTER: &str = "payments";

/// The gateway the account holds.
const HELD: &str = "edge";

/// The gateway the account held and deleted.
const DELETED: &str = "retired";

/// The modelled error this surface answers a gateway reference it will not act on with.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The whole sentence that refusal carries: one fixed sentence covering both a caller that
/// may not act on the gateway and a gateway that is not there, echoing nothing the request
/// carried.
const REFERENCE_DENIED: &str = "You are not authorized to perform this operation on the \
                                specified gateway, or it does not exist.";

/// Create one gateway and answer its ARN. Deletion protection is off, so the row that ends a
/// gateway's lifecycle has nothing in its way (`CreateGateway$deletionProtection` defaults to
/// on).
async fn create_gateway(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateGateway",
        json!({
            "name": name,
            "infrastructureRoleArn": infrastructure_role(),
            "deletionProtection": false,
            "configuration": { "hostSharedAlb": {} },
        }),
        case,
    )
    .await;
    gateway_arn_of(&created, name, case)
}

#[tokio::test]
async fn a_gateway_filter_naming_no_gateway_of_the_account_is_refused() {
    let case = "gateway filters";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    let held = create_gateway(&router, HELD, case).await;
    let retired = create_gateway(&router, DELETED, case).await;
    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": HELD, "cluster": CLUSTER }),
        case,
    )
    .await;
    // The second gateway is associated with nothing, so its lifecycle can be ended: a
    // reference to it then resolves nothing, exactly as a name nothing was created under.
    ok(
        &router,
        "DeleteGateway",
        json!({ "gateway": DELETED }),
        case,
    )
    .await;

    // The control: the gateway the account HOLDS is resolved by either form of its
    // reference, and the listing reports the association it holds.
    for (row, reference) in [
        ("the gateway's name", HELD.to_string()),
        ("the gateway's ARN", held.clone()),
    ] {
        let body = ok(
            &router,
            "ListGatewayClusterAssociations",
            json!({ "gateway": reference }),
            row,
        )
        .await;
        let associations = list(&body, "gatewayClusterAssociations", row);
        assert_eq!(
            associations.len(),
            1,
            "case {row:?}: expected the one association the gateway holds, got {body}"
        );
        assert_eq!(
            string(&associations[0], "gatewayArn", row),
            held,
            "case {row:?}: expected the association of the gateway the filter named, got \
             {body}"
        );
    }

    // And every NAME that resolves no gateway of this account earns the one sentence this
    // surface publishes for it.
    for (row, reference) in [
        ("a name no gateway was created under", "never-made".to_string()),
        ("the name of a deleted gateway", DELETED.to_string()),
    ] {
        let (code, message) = refusal(
            &router,
            "ListGatewayClusterAssociations",
            json!({ "gateway": reference }),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (ACCESS_DENIED, REFERENCE_DENIED),
            "case {row:?}: expected this surface's refusal of {reference:?}, got {code} with \
             {message:?}"
        );
    }

    // An ARN names one gateway whatever this account holds under it, so the filter selects the
    // associations of that gateway — none, for a gateway the account does not hold.
    for (row, reference) in [
        ("the ARN of a deleted gateway", retired.clone()),
        (
            "an ARN of this Region and account whose name nothing holds",
            held.replace(&format!("gateway/{HELD}/"), "gateway/absent/"),
        ),
    ] {
        let body = ok(
            &router,
            "ListGatewayClusterAssociations",
            json!({ "gateway": reference }),
            row,
        )
        .await;
        assert!(
            list(&body, "gatewayClusterAssociations", row).is_empty(),
            "case {row:?}: expected {reference:?} to select no association, got {body}"
        );
    }

    // The SIBLING listing of the same surface answers both of those names the same way: it reads
    // gateways too, so a name it resolves nothing for earns the same one sentence, whether the
    // account never held the gateway or held it and deleted it.
    for (row, reference) in [
        (
            "the sibling route listing: a name no gateway was created under",
            "never-made".to_string(),
        ),
        (
            "the sibling route listing: the name of a deleted gateway",
            DELETED.to_string(),
        ),
    ] {
        let (code, message) = refusal(
            &router,
            "ListGatewayRoutes",
            json!({ "gateway": reference }),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (ACCESS_DENIED, REFERENCE_DENIED),
            "case {row:?}: expected this surface's refusal of {reference:?}, got {code} with \
             {message:?}"
        );
    }

    // Nothing the refusals touched moved: the association the held gateway carries is still
    // reported by the listing that names no filter at all.
    let row = "after the refusals";
    let body = ok(&router, "ListGatewayClusterAssociations", json!({}), row).await;
    assert_eq!(
        list(&body, "gatewayClusterAssociations", row).len(),
        1,
        "case {row:?}: expected the account's one association to be reported still, got {body}"
    );
}
