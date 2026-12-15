// SPDX-License-Identifier: CC0-1.0

//! The role an opt-in brings into the account, driven end to end over the wire
//! with the service that OWNS that role mounted beside this one.
//!
//! The rule under test: **opting an account in creates this service's
//! service-linked role in the account's IAM — under the name AWS publishes for
//! this service's principal, filed under the path IAM reserves for such a role —
//! and no other enrollment status creates one.** `smithy_query(query="doc",
//! shape="UpdateEnrollmentStatus")`: "When you opt in, Cost Optimization Hub
//! automatically creates a service-linked role in your account to access its
//! data." The role is IAM's record of the account, so every assertion reads it
//! back through IAM's OWN `ListRoles` rather than out of a store.
//!
//! The rows span what the rule generalises over: every status the service accepts
//! on the wire (`state::ENROLLMENT_STATUS_WIRE_VALUES`, of which exactly one is
//! the opt-in), crossed with each form the member-account flag takes (asked for,
//! declined, omitted), since the role is the ACCOUNT's whatever the request says
//! about the organization — and, beside the table, a repeated opt-in, which
//! establishes no second role, and the opt-out that follows one, which leaves the
//! role where it is: such a role is removed only when the account asks IAM to
//! delete it.

use std::sync::Arc;

use serde_json::json;
use service_com_amazonaws_costoptimizationhub_costoptimizationhubservice as cost_optimization_hub;
use service_com_amazonaws_costoptimizationhub_costoptimizationhubservice::state::{
    ENROLLMENT_STATUS_WIRE_VALUES, SERVICE_PRINCIPAL, STATUS_ACTIVE, STATUS_INACTIVE,
};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use smithy_server_runtime::MultiServiceRouter;

use crate::cost_optimization_hub::ok;

/// One emulator holding BOTH services on one engine: this service, and the IAM
/// service that owns the role an opt-in establishes.
fn router_with_iam() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // In-process tests sign with a placeholder key; signature verification is a
    // front-door setting, not part of what this suite is about.
    router.set_request_authentication(false);
    router.register_service(cost_optimization_hub::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only
/// RFC 3986's unreserved characters literal.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// The text of every `<tag>` element of an awsQuery XML answer.
fn elements(body: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else {
            break;
        };
        found.push(after[..end].to_string());
        rest = &after[end + close.len()..];
    }
    found
}

/// One awsQuery call against the IAM service beside this one, answered with the
/// status and the XML body.
async fn iam_call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("the request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8(response.body().to_vec()).expect("a UTF-8 response body");
    (status, body)
}

/// The `(RoleName, Arn)` pairs IAM reports under the path it files this service's
/// service-linked role under — the question that needs no role name of its own,
/// since the name is the one IAM publishes.
async fn linked_roles(router: &MultiServiceRouter, case: &str) -> Vec<(String, String)> {
    let path = iam::service_linked_role_path(SERVICE_PRINCIPAL);
    let (status, body) = iam_call(router, "ListRoles", &[("PathPrefix", path.as_str())]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListRoles under {path:?} expected HTTP 200, got {status} with {body}"
    );
    let names = elements(&body, "RoleName");
    let arns = elements(&body, "Arn");
    names.into_iter().zip(arns).collect()
}

/// The name AWS publishes for this service's service-linked role, read from the
/// service rather than copied here, so this suite cannot drift from the name the
/// opt-in writes under.
fn published_role_name() -> &'static str {
    cost_optimization_hub::state::service_linked_role_name()
        .expect("IAM publishes a service-linked role name for this service's principal")
}

/// The ARN that role carries: IAM's own spelling of a role at the reserved path of
/// this service's principal.
fn published_role_arn() -> String {
    iam::role_arn(
        &iam::service_linked_role_path(SERVICE_PRINCIPAL),
        published_role_name(),
    )
}

/// RULE: opting in creates this service's service-linked role in the account's
/// IAM, and no other enrollment status creates one — whatever the request says
/// about the organization's member accounts.
#[tokio::test]
async fn opting_in_creates_the_service_linked_role_and_no_other_status_does() {
    for status in ENROLLMENT_STATUS_WIRE_VALUES {
        for include_member_accounts in [Some(true), Some(false), None] {
            let case = format!("status {status}, includeMemberAccounts {include_member_accounts:?}");
            let router = router_with_iam();
            // Before the call the account holds no role of this service: what the
            // opt-in establishes is observable as a change.
            assert!(
                linked_roles(&router, &case).await.is_empty(),
                "case {case:?}: expected the account to hold no role of this service before \
                 the call, got {:?}",
                linked_roles(&router, &case).await
            );

            let mut request = json!({ "status": status });
            if let Some(asked) = include_member_accounts {
                request["includeMemberAccounts"] = json!(asked);
            }
            let answered = ok(&router, "UpdateEnrollmentStatus", &request).await;
            assert_eq!(
                answered["status"].as_str(),
                Some(*status),
                "case {case:?}: expected the status written back, got {answered}"
            );

            let held = linked_roles(&router, &case).await;
            let expected: Vec<(String, String)> = if *status == STATUS_ACTIVE {
                vec![(published_role_name().to_string(), published_role_arn())]
            } else {
                Vec::new()
            };
            assert_eq!(
                held, expected,
                "case {case:?}: expected IAM to report {expected:?} under this service's \
                 reserved path, got {held:?}"
            );
        }
    }
}

/// RULE: the role an opt-in establishes is the account's one record of it — a
/// repeated opt-in establishes no second role, and the opt-out that follows one
/// leaves it in place, because a service-linked role is removed only when the
/// account asks IAM to delete it.
#[tokio::test]
async fn the_role_an_opt_in_established_survives_a_repeat_and_an_opt_out() {
    let router = router_with_iam();
    let established = vec![(published_role_name().to_string(), published_role_arn())];
    // (case, the status the call sets)
    let calls = [
        ("the first opt-in", STATUS_ACTIVE),
        ("a repeated opt-in", STATUS_ACTIVE),
        ("the opt-out that follows it", STATUS_INACTIVE),
        ("an opt-in after that opt-out", STATUS_ACTIVE),
    ];
    for (case, status) in calls {
        ok(&router, "UpdateEnrollmentStatus", &json!({ "status": status })).await;
        let held = linked_roles(&router, case).await;
        assert_eq!(
            held, established,
            "case {case:?}: expected the account to hold exactly the role the opt-in \
             established, got {held:?}"
        );
    }
}

/// RULE: the role the opt-in writes is the record IAM's own reader answers with —
/// filed under the reserved path of this service's principal and carrying the
/// trust policy that lets this service assume it, which is what makes it the role
/// `iam:CreateServiceLinkedRole` would have minted for the same principal.
#[tokio::test]
async fn the_established_role_reads_back_through_iams_own_reader() {
    let router = router_with_iam();
    ok(
        &router,
        "UpdateEnrollmentStatus",
        &json!({ "status": STATUS_ACTIVE }),
    )
    .await;

    let case = "GetRole after the opt-in";
    let (status, body) = iam_call(
        &router,
        "GetRole",
        &[("RoleName", published_role_name())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body}"
    );
    assert_eq!(
        elements(&body, "Arn"),
        vec![published_role_arn()],
        "case {case:?}: expected the published ARN, got {body}"
    );
    assert_eq!(
        elements(&body, "Path"),
        vec![iam::service_linked_role_path(SERVICE_PRINCIPAL)],
        "case {case:?}: expected the reserved path, got {body}"
    );
    // The document is percent-encoded in the answer, so the principal is matched
    // on the encoded form of the one pair that names it.
    let document = elements(&body, "AssumeRolePolicyDocument")
        .first()
        .cloned()
        .unwrap_or_default();
    assert!(
        document.contains(&form_encode(SERVICE_PRINCIPAL)),
        "case {case:?}: expected the trust policy to name {SERVICE_PRINCIPAL}, got {document:?}"
    );
}
