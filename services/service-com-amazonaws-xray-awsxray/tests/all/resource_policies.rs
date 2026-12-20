// SPDX-License-Identifier: CC0-1.0

//! The account's X-Ray RESOURCE POLICIES over the wire: `PutResourcePolicy`,
//! `ListResourcePolicies` and `DeleteResourcePolicy`.
//!
//! The rules under test, each asserted over a TABLE whose rows differ along what the
//! rule generalises over:
//!
//! * a put STORES the grant under the name it gives it and the account's listing
//!   reports it back — the document as submitted, the revision in force and the instant
//!   it was written — and a put of a name already held stores the NEXT revision of that
//!   policy rather than a second one (the rows differ along the document's shape, its
//!   principal and how many puts the name has had);
//! * a document that is not a policy in the IAM JSON policy language is refused with
//!   `MalformedPolicyDocumentException` and NOTHING is stored (the rows differ along
//!   which clause of the language the text breaks: not JSON at all, JSON that is not an
//!   object, no statement, a statement with no effect, no action, no principal);
//! * the published limits are the service's: a document past 5 KB is
//!   `PolicySizeLimitExceededException` and a sixth policy in one Region is
//!   `PolicyCountLimitExceededException`, each at the bound and one past it;
//! * a stated `PolicyRevisionId` is atomic: the revision in force goes through, `0`
//!   means the name must still be free, and anything else — including every revision
//!   stated for a name the account does not hold, which has none in force — is
//!   `InvalidPolicyRevisionIdException` with the stored policy untouched, refused in
//!   each call's own words — a put says the policy was modified, a delete that it was
//!   modified or deleted — each naming the policy the REQUEST named;
//! * the lockout safety check refuses a document that denies the CALLER of the request
//!   the write of a resource policy, whichever spelling names that caller (the
//!   wildcard, its own ARN, its account, the negated spelling), and serves one that
//!   leaves it able to write (another principal, another action, another resource, an
//!   allow) — unless `BypassPolicyLockoutCheck` waives the check;
//! * a policy belongs to the Region it was stored in: the same name is free in every
//!   other Region, and a delete addresses the account's policy in the Region the request
//!   is signed for;
//! * `ListResourcePolicies` serves the whole listing and hands out no cursor, so any
//!   `NextToken` is refused; `DeleteResourcePolicy` removes the policy it names and
//!   refuses a name the account does not hold.
//!
//! The spelling a stored document is REPORTED in is the rule beside this one, in
//! `resource_policy_document_rendering.rs`; every document here is written in the
//! spelling that rendering answers with, so these cases read it back unchanged.
//!
//! Every case drives the same front door the production router does — a
//! `MultiServiceRouter` with this service mounted, addressed by the `xray` endpoint host,
//! speaking restJson1 — so the assertions are about HTTP responses, not internal state.

use serde_json::{json, Value};

use super::xray_wire::{Answer, Xray};

/// The URIs of the three calls under test, as their own `@http` bindings name them.
const PUT: &str = "/PutResourcePolicy";
const LIST: &str = "/ListResourcePolicies";
const DELETE: &str = "/DeleteResourcePolicy";

/// One well-formed grant document: an X-Ray resource policy lets another account send
/// trace data in, which is a statement with an effect, an action and a principal.
///
/// Written in the spelling the service's own rendering of a policy answers with — one
/// action as the bare string — so the document this builds is a FIXED POINT of that
/// rendering and the cases below can speak of "the document as submitted". WHICH
/// spellings the rendering rewrites is the one rule the suite beside this one
/// (`resource_policy_document_rendering.rs`) asserts.
fn grant(principal: &str, action: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "CrossAccountTraceIngestion",
            "Effect": "Allow",
            "Principal": { "AWS": principal },
            "Action": action
        }]
    })
    .to_string()
}

/// The policies the account's listing reports in `region`.
async fn listed(xray: &Xray, region: &str) -> Vec<Value> {
    let answer = xray.call_in_region(region, LIST, &json!({})).await;
    assert_eq!(
        answer.status, 200,
        "ListResourcePolicies must answer 200, got {answer:?}"
    );
    answer
        .get("ResourcePolicies")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The listed policy of `name`, if the account holds one in `region`.
async fn held(xray: &Xray, region: &str, name: &str) -> Option<Value> {
    listed(xray, region)
        .await
        .into_iter()
        .find(|policy| policy.get("PolicyName").and_then(Value::as_str) == Some(name))
}

/// A string member of a JSON object, or `None`.
fn string<'a>(value: &'a Value, member: &str) -> Option<&'a str> {
    value.get(member).and_then(Value::as_str)
}

/// The error shape a refusal resolved to, which restJson1 carries in `x-amzn-errortype`.
fn refused_as(answer: &Answer) -> &str {
    answer.error_type.as_deref().unwrap_or_default()
}

// =============================================================================
// 1. A put stores the grant, and the listing reports it back
// =============================================================================

#[tokio::test]
async fn a_put_stores_the_policy_and_the_listing_reports_it_back() {
    let xray = Xray::new();
    // (case, policy name, the document the put carries)
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "a grant to another account",
            "cross-account-ingestion",
            grant("arn:aws:iam::111111111111:root", "xray:PutTraceSegments"),
        ),
        (
            "a grant to a service principal, naming every action of this service",
            "service_principal.grant",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": "application-signals.amazonaws.com" },
                    "Action": "xray:*"
                }]
            })
            .to_string(),
        ),
        (
            "a document whose statement is a bare object rather than a list",
            "single+statement=policy",
            json!({
                "Statement": {
                    "Effect": "Allow",
                    "Principal": { "AWS": "*" },
                    "Action": "xray:PutTelemetryRecords"
                }
            })
            .to_string(),
        ),
    ];

    for (case, name, document) in &rows {
        let answer = xray
            .call(PUT, &json!({ "PolicyName": name, "PolicyDocument": document }))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: PutResourcePolicy must answer 200, got {answer:?}"
        );
        let stored = answer.get("ResourcePolicy").clone();
        assert_eq!(
            string(&stored, "PolicyName"),
            Some(*name),
            "case {case:?}: expected the policy to be named {name:?}, got {stored}"
        );
        assert_eq!(
            string(&stored, "PolicyDocument"),
            Some(document.as_str()),
            "case {case:?}: expected the document as submitted, got {stored}"
        );
        assert_eq!(
            string(&stored, "PolicyRevisionId"),
            Some("1"),
            "case {case:?}: expected the first revision of a new policy, got {stored}"
        );
        assert!(
            stored.get("LastUpdatedTime").is_some_and(|at| at.is_number()),
            "case {case:?}: expected the instant the revision was written, got {stored}"
        );

        // The account's own listing reports exactly what the put answered.
        let reported = held(&xray, "us-east-1", name)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report the policy"));
        assert_eq!(
            reported, stored,
            "case {case:?}: expected the listing to report the stored policy {stored}, got \
             {reported}"
        );
    }

    // All of them, once, in `PolicyName` order — a put of a new name adds a policy
    // rather than replacing one.
    let mut names: Vec<String> = listed(&xray, "us-east-1")
        .await
        .iter()
        .filter_map(|policy| string(policy, "PolicyName").map(str::to_string))
        .collect();
    let mut expected: Vec<String> = rows.iter().map(|(_, name, _)| (*name).to_string()).collect();
    expected.sort();
    names.sort();
    assert_eq!(
        names, expected,
        "expected the account's listing to hold every stored policy, got {names:?}"
    );
}

#[tokio::test]
async fn a_put_of_a_held_name_stores_the_next_revision_of_that_policy() {
    let xray = Xray::new();
    let name = "replaced-in-place";
    // Each put states a different grant, so what the listing reports says which
    // revision is in force.
    let documents = [
        grant("arn:aws:iam::111111111111:root", "xray:PutTraceSegments"),
        grant("arn:aws:iam::222222222222:root", "xray:PutTelemetryRecords"),
        grant("arn:aws:iam::333333333333:root", "xray:GetTraceSummaries"),
    ];

    for (index, document) in documents.iter().enumerate() {
        let case = format!("put {} of {name}", index + 1);
        let answer = xray
            .call(PUT, &json!({ "PolicyName": name, "PolicyDocument": document }))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: PutResourcePolicy must answer 200, got {answer:?}"
        );
        let expected_revision = (index + 1).to_string();
        assert_eq!(
            string(&answer.get("ResourcePolicy").clone(), "PolicyRevisionId"),
            Some(expected_revision.as_str()),
            "case {case:?}: expected revision {expected_revision:?}, got {:?}",
            answer.body
        );

        let policies = listed(&xray, "us-east-1").await;
        assert_eq!(
            policies.len(),
            1,
            "case {case:?}: expected the one policy of that name, got {policies:?}"
        );
        assert_eq!(
            string(&policies[0], "PolicyDocument"),
            Some(document.as_str()),
            "case {case:?}: expected the document this put stored, got {:?}",
            policies[0]
        );
    }
}

// =============================================================================
// 2. A document that is not a policy is refused, and nothing is stored
// =============================================================================

#[tokio::test]
async fn a_document_that_is_not_a_policy_is_refused_and_stores_nothing() {
    let xray = Xray::new();
    // (case, the text the put carries) — one row per clause of the IAM JSON policy
    // language a resource-based document has to satisfy.
    let rows: Vec<(&str, String)> = vec![
        ("not JSON at all", "this is not a policy".to_string()),
        ("JSON that is not an object", json!(["Allow"]).to_string()),
        ("a JSON scalar", json!(5).to_string()),
        ("an object with no statement", json!({ "Version": "2012-10-17" }).to_string()),
        (
            "a policy version that does not exist",
            json!({
                "Version": "2525-01-01",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "AWS": "*" },
                    "Action": "xray:PutTraceSegments"
                }]
            })
            .to_string(),
        ),
        (
            "a statement with no effect",
            json!({
                "Statement": [{
                    "Principal": { "AWS": "*" },
                    "Action": "xray:PutTraceSegments"
                }]
            })
            .to_string(),
        ),
        (
            "a statement naming no action",
            json!({
                "Statement": [{ "Effect": "Allow", "Principal": { "AWS": "*" } }]
            })
            .to_string(),
        ),
        (
            "a statement naming no principal, which a resource policy has to",
            json!({
                "Statement": [{ "Effect": "Allow", "Action": "xray:PutTraceSegments" }]
            })
            .to_string(),
        ),
    ];

    for (case, document) in &rows {
        let answer = xray
            .call(
                PUT,
                &json!({ "PolicyName": "refused-document", "PolicyDocument": document }),
            )
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {answer:?}"
        );
        assert_eq!(
            refused_as(&answer),
            "MalformedPolicyDocumentException",
            "case {case:?}: expected MalformedPolicyDocumentException, got {answer:?}"
        );
        // X-Ray words no message for this class, so the answer carries the code alone and a
        // caller's SDK is what renders the exception from it.
        assert_eq!(
            answer.message(),
            None,
            "case {case:?}: expected no message of the service's own, got {answer:?}"
        );
        assert!(
            held(&xray, "us-east-1", "refused-document").await.is_none(),
            "case {case:?}: expected nothing to be stored for a refused document"
        );
    }
}

// =============================================================================
// 3. The published limits
// =============================================================================

/// The largest document the API takes: "the maximum size of each resource policy is
/// 5KB" (`PutResourcePolicy`'s own documentation).
const MAX_POLICY_BYTES: usize = 5 * 1024;

/// A grant padded to EXACTLY `bytes`, by widening its `Sid` — a document that is still a
/// policy whatever its size, so the only thing a row at the bound tests is the bound.
fn padded_grant(bytes: usize) -> String {
    let document = |sid: &str| {
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": sid,
                "Effect": "Allow",
                "Principal": { "AWS": "arn:aws:iam::111111111111:root" },
                "Action": ["xray:PutTraceSegments"]
            }]
        })
        .to_string()
    };
    let empty = document("");
    let padding = bytes.saturating_sub(empty.len());
    document(&"A".repeat(padding))
}

#[tokio::test]
async fn a_document_past_the_published_size_is_refused() {
    let xray = Xray::new();
    // (case, the document's size in bytes, whether the put is served)
    let rows: &[(&str, usize, bool)] = &[
        ("well inside the bound", 512, true),
        ("exactly at the bound", MAX_POLICY_BYTES, true),
        ("one byte past the bound", MAX_POLICY_BYTES + 1, false),
        ("far past the bound", MAX_POLICY_BYTES * 2, false),
    ];

    for (case, bytes, served) in rows {
        let document = padded_grant(*bytes);
        assert_eq!(
            document.len(),
            *bytes,
            "case {case:?}: the row's own document must be {bytes} bytes, got {}",
            document.len()
        );
        let name = format!("sized-{bytes}");
        let answer = xray
            .call(PUT, &json!({ "PolicyName": name, "PolicyDocument": document }))
            .await;
        if *served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the put to be served, got {answer:?}"
            );
            assert!(
                held(&xray, "us-east-1", &name).await.is_some(),
                "case {case:?}: expected the policy to be stored"
            );
        } else {
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {answer:?}"
            );
            assert_eq!(
                refused_as(&answer),
                "PolicySizeLimitExceededException",
                "case {case:?}: expected PolicySizeLimitExceededException, got {answer:?}"
            );
            assert!(
                held(&xray, "us-east-1", &name).await.is_none(),
                "case {case:?}: expected nothing to be stored past the size bound"
            );
        }
    }
}

/// The most policies one account holds: "each Amazon Web Services account can have a
/// maximum of 5 resource policies" (`PutResourcePolicy`'s own documentation).
const MAX_POLICIES: usize = 5;

#[tokio::test]
async fn the_account_holds_at_most_the_published_number_of_policies() {
    let xray = Xray::new();
    let document = grant("arn:aws:iam::111111111111:root", "xray:PutTraceSegments");

    for index in 1..=MAX_POLICIES {
        let case = format!("policy {index} of {MAX_POLICIES}");
        let answer = xray
            .call(
                PUT,
                &json!({ "PolicyName": format!("quota-{index}"), "PolicyDocument": document }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the put to be served inside the quota, got {answer:?}"
        );
    }

    // One past the quota is refused, and the account still holds exactly its five.
    let over = xray
        .call(
            PUT,
            &json!({ "PolicyName": "quota-over", "PolicyDocument": document }),
        )
        .await;
    assert_eq!(
        over.status, 400,
        "expected HTTP 400 for a policy past the quota, got {over:?}"
    );
    assert_eq!(
        refused_as(&over),
        "PolicyCountLimitExceededException",
        "expected PolicyCountLimitExceededException, got {over:?}"
    );
    assert_eq!(
        listed(&xray, "us-east-1").await.len(),
        MAX_POLICIES,
        "expected the account to hold exactly {MAX_POLICIES} policies"
    );

    // A put that REPLACES one of them is not a new policy, so the quota does not
    // refuse it.
    let replacing = xray
        .call(
            PUT,
            &json!({ "PolicyName": "quota-1", "PolicyDocument": document }),
        )
        .await;
    assert_eq!(
        replacing.status, 200,
        "expected a put over a held name to be served at the quota, got {replacing:?}"
    );

    // And another Region's keyspace is its own: the quota is counted where the policy
    // lives.
    let elsewhere = xray
        .call_in_region(
            "eu-west-1",
            PUT,
            &json!({ "PolicyName": "quota-over", "PolicyDocument": document }),
        )
        .await;
    assert_eq!(
        elsewhere.status, 200,
        "expected the same name to be free in another Region, got {elsewhere:?}"
    );
    assert_eq!(
        listed(&xray, "eu-west-1").await.len(),
        1,
        "expected the other Region to hold only its own policy"
    );
}

// =============================================================================
// 4. A stated revision makes the write atomic
// =============================================================================

#[tokio::test]
async fn a_stated_revision_is_judged_against_the_revision_in_force() {
    let xray = Xray::new();
    let document = grant("arn:aws:iam::111111111111:root", "xray:PutTraceSegments");
    let other = grant("arn:aws:iam::222222222222:root", "xray:PutTraceSegments");

    // `0` says the name must still be free, which it is.
    let created = xray
        .call(
            PUT,
            &json!({
                "PolicyName": "atomic",
                "PolicyDocument": document,
                "PolicyRevisionId": "0"
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected a put stating revision 0 of a free name to be served, got {created:?}"
    );

    // (case, the revision the put states, whether it is served)
    let rows: &[(&str, &str, bool)] = &[
        ("the revision in force", "1", true),
        ("the revision that is now in force", "2", true),
        ("a revision that has passed", "1", false),
        ("a revision that was never minted", "77", false),
        ("the reserved 0 of a name already held", "0", false),
        ("a revision that is not a count at all", "latest", false),
    ];

    for (case, revision, served) in rows {
        let before = held(&xray, "us-east-1", "atomic")
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the policy must be there"));
        let answer = xray
            .call(
                PUT,
                &json!({
                    "PolicyName": "atomic",
                    "PolicyDocument": other,
                    "PolicyRevisionId": revision
                }),
            )
            .await;
        let after = held(&xray, "us-east-1", "atomic")
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the policy must still be there"));
        if *served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the put to be served, got {answer:?}"
            );
            assert_ne!(
                string(&after, "PolicyRevisionId"),
                string(&before, "PolicyRevisionId"),
                "case {case:?}: expected the revision to be counted up, got {after}"
            );
        } else {
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {answer:?}"
            );
            assert_eq!(
                refused_as(&answer),
                "InvalidPolicyRevisionIdException",
                "case {case:?}: expected InvalidPolicyRevisionIdException, got {answer:?}"
            );
            assert_eq!(
                after, before,
                "case {case:?}: expected the stored policy to be untouched, got {after}"
            );
        }
    }

    // A revision stated for a policy that is not there matches nothing either.
    let absent = xray
        .call(
            PUT,
            &json!({
                "PolicyName": "never-stored",
                "PolicyDocument": document,
                "PolicyRevisionId": "1"
            }),
        )
        .await;
    assert_eq!(
        refused_as(&absent),
        "InvalidPolicyRevisionIdException",
        "expected a revision stated for an absent policy to be refused, got {absent:?}"
    );
    assert!(
        held(&xray, "us-east-1", "never-stored").await.is_none(),
        "expected nothing to be stored for a refused revision"
    );
}

// =============================================================================
// 5. The delete, the listing's pagination and the Region a policy lives in
// =============================================================================

#[tokio::test]
async fn a_delete_removes_the_policy_it_names_in_the_region_it_is_signed_for() {
    let xray = Xray::new();
    let document = grant("arn:aws:iam::111111111111:root", "xray:PutTraceSegments");
    // The same name in two Regions: a policy belongs to the Region it was stored in.
    for region in ["us-east-1", "eu-west-1"] {
        let stored = xray
            .call_in_region(
                region,
                PUT,
                &json!({ "PolicyName": "two-regions", "PolicyDocument": document }),
            )
            .await;
        assert_eq!(
            stored.status, 200,
            "region {region:?}: PutResourcePolicy must answer 200, got {stored:?}"
        );
    }

    // A delete stating the revision in force removes exactly that policy.
    let revision = held(&xray, "us-east-1", "two-regions")
        .await
        .and_then(|policy| string(&policy, "PolicyRevisionId").map(str::to_string))
        .expect("the stored policy carries its revision");
    let stale = xray
        .call(
            DELETE,
            &json!({ "PolicyName": "two-regions", "PolicyRevisionId": "9" }),
        )
        .await;
    assert_eq!(
        refused_as(&stale),
        "InvalidPolicyRevisionIdException",
        "expected a delete stating another revision to be refused, got {stale:?}"
    );
    assert!(
        held(&xray, "us-east-1", "two-regions").await.is_some(),
        "expected a refused delete to leave the policy in place"
    );

    let deleted = xray
        .call(
            DELETE,
            &json!({ "PolicyName": "two-regions", "PolicyRevisionId": revision }),
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "expected the delete to be served, got {deleted:?}"
    );
    assert!(
        held(&xray, "us-east-1", "two-regions").await.is_none(),
        "expected the policy to be gone from the Region it was deleted in"
    );
    assert!(
        held(&xray, "eu-west-1", "two-regions").await.is_some(),
        "expected the other Region's policy of the same name to be untouched"
    );

    // A name the account does not hold names nothing to delete.
    let missing = xray
        .call(DELETE, &json!({ "PolicyName": "two-regions" }))
        .await;
    assert_eq!(
        missing.status, 400,
        "expected HTTP 400 for a policy the account does not hold, got {missing:?}"
    );
    assert_eq!(
        refused_as(&missing),
        "InvalidRequestException",
        "expected InvalidRequestException, got {missing:?}"
    );
    assert_eq!(
        missing.message(),
        Some("The resource policy two-regions does not exist."),
        "expected the refusal to name the policy, got {missing:?}"
    );
}

#[tokio::test]
async fn the_listing_hands_out_no_cursor_so_any_token_is_refused() {
    let xray = Xray::new();
    let document = grant("arn:aws:iam::111111111111:root", "xray:PutTraceSegments");
    let stored = xray
        .call(PUT, &json!({ "PolicyName": "paged", "PolicyDocument": document }))
        .await;
    assert_eq!(
        stored.status, 200,
        "PutResourcePolicy must answer 200, got {stored:?}"
    );

    // The whole listing is one answer, so no cursor comes back.
    let page = xray.call(LIST, &json!({})).await;
    assert!(
        page.get("NextToken").is_null(),
        "expected no cursor from a listing that serves everything, got {page:?}"
    );

    // (case, the token the read states)
    for (case, token) in [
        ("a token nothing issued", "Zm9v"),
        ("a token the maximum length allows", &"a".repeat(100)),
    ] {
        let answer = xray.call(LIST, &json!({ "NextToken": token })).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {answer:?}"
        );
        assert_eq!(
            refused_as(&answer),
            "InvalidRequestException",
            "case {case:?}: expected InvalidRequestException, got {answer:?}"
        );
    }
}

// =============================================================================
// 6. The lockout safety check
// =============================================================================

/// The principal this emulator's own published credential speaks for — the identity
/// `sts:GetCallerIdentity` reports for the key every call of this suite is signed with
/// (`::service_common::caller_principal`, the one definition STS and IAM both answer
/// from). A document naming THIS is a document naming the caller.
fn caller_arn() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

/// A one-statement document whose `Effect` is `effect`, naming principals at `element`
/// (`Principal` or its complement `NotPrincipal`), covering `action` over `resource`.
///
/// Every row of the lockout tables below is one of these, so a row states only what it
/// varies: the effect, the principal element and its spelling, the action and the
/// resource.
fn statement(
    effect: &str,
    element: &str,
    principal: Value,
    action: &str,
    resource: &str,
) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "PolicyWrites",
            "Effect": effect,
            element: principal,
            "Action": action,
            "Resource": resource
        }]
    })
    .to_string()
}

#[tokio::test]
async fn a_document_that_locks_the_caller_out_is_refused_unless_bypassed() {
    let xray = Xray::new();
    let caller = caller_arn();
    let account = ::engine::emulator_account_id().to_string();
    let account_root = format!("arn:aws:iam::{account}:root");
    // Documents that deny the CALLER of the request the write of a resource policy —
    // what `BypassPolicyLockoutCheck` exists to waive. The rows differ along the
    // spelling the statement names that caller by (the wildcard, bare and under a
    // principal type and among a list; the caller's own ARN; the account that holds it,
    // by root ARN and by id; every principal OUTSIDE a set the caller is not in) and
    // along the action element that covers the write.
    let rows: Vec<(&str, String)> = vec![
        (
            "a bare wildcard principal",
            statement("Deny", "Principal", json!("*"), "xray:PutResourcePolicy", "*"),
        ),
        (
            "the wildcard under a principal type",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": "*" }),
                "xray:PutResourcePolicy",
                "*",
            ),
        ),
        (
            "the wildcard in a list of identifiers, denying every action of the service",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": ["arn:aws:iam::111111111111:root", "*"] }),
                "xray:*",
                "*",
            ),
        ),
        (
            "the caller's own principal ARN",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": caller }),
                "xray:PutResourcePolicy",
                "*",
            ),
        ),
        (
            "the caller's account, by its root ARN",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": account_root }),
                "xray:PutResourcePolicy",
                "*",
            ),
        ),
        (
            "the caller's account, by its id",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": account }),
                "xray:*",
                "*",
            ),
        ),
        (
            "the caller among a list of named identifiers",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": ["arn:aws:iam::111111111111:root", caller] }),
                "xray:PutResourcePolicy",
                "*",
            ),
        ),
        (
            "every principal outside a set the caller is not in",
            statement(
                "Deny",
                "NotPrincipal",
                json!({ "AWS": "arn:aws:iam::111111111111:root" }),
                "xray:PutResourcePolicy",
                "*",
            ),
        ),
    ];

    for (index, (case, lockout)) in rows.iter().enumerate() {
        let name = format!("lockout-{index}");
        let refused = xray
            .call(PUT, &json!({ "PolicyName": name, "PolicyDocument": lockout }))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {refused:?}"
        );
        assert_eq!(
            refused_as(&refused),
            "LockoutPreventionException",
            "case {case:?}: expected the lockout safety check to refuse the document, got \
             {refused:?}"
        );
        assert!(
            held(&xray, "us-east-1", &name).await.is_none(),
            "case {case:?}: expected nothing to be stored for a refused document"
        );

        // The same document goes through where the request waives the check.
        let bypassed = xray
            .call(
                PUT,
                &json!({
                    "PolicyName": name,
                    "PolicyDocument": lockout,
                    "BypassPolicyLockoutCheck": true
                }),
            )
            .await;
        assert_eq!(
            bypassed.status, 200,
            "case {case:?}: expected the waived put to be served, got {bypassed:?}"
        );
        assert!(
            held(&xray, "us-east-1", &name).await.is_some(),
            "case {case:?}: expected the waived put to store the policy"
        );
        // The account holds at most five policies, so the row gives its place back
        // rather than deciding whether the next row's put fits.
        let removed = xray.call(DELETE, &json!({ "PolicyName": name })).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: expected the row's policy to be removed, got {removed:?}"
        );
    }
}

#[tokio::test]
async fn a_document_that_leaves_the_caller_able_to_write_is_served() {
    let xray = Xray::new();
    let caller = caller_arn();
    let group = format!(
        "arn:aws:xray:us-east-1:{}:group/elsewhere/0123456789ab",
        ::engine::emulator_account_id()
    );
    // Documents the lockout safety check does NOT refuse, each one statement away from a
    // row above: the deny names another principal, or another action, or another
    // resource; the statement grants rather than denies; the negated spelling excludes
    // the caller itself.
    let rows: Vec<(&str, String)> = vec![
        (
            "a deny naming another account's principal",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": "arn:aws:iam::111111111111:root" }),
                "xray:PutResourcePolicy",
                "*",
            ),
        ),
        (
            "a deny of another action of this service",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": caller.clone() }),
                "xray:GetGroup",
                "*",
            ),
        ),
        (
            "a deny of the write over another resource",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": caller.clone() }),
                "xray:PutResourcePolicy",
                &group,
            ),
        ),
        (
            "an ALLOW of the write to the caller",
            statement(
                "Allow",
                "Principal",
                json!({ "AWS": caller.clone() }),
                "xray:PutResourcePolicy",
                "*",
            ),
        ),
        (
            "a deny of every principal BUT the caller",
            statement(
                "Deny",
                "NotPrincipal",
                json!({ "AWS": caller.clone() }),
                "xray:PutResourcePolicy",
                "*",
            ),
        ),
    ];

    for (index, (case, document)) in rows.iter().enumerate() {
        let name = format!("no-lockout-{index}");
        let served = xray
            .call(PUT, &json!({ "PolicyName": name, "PolicyDocument": document }))
            .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the put to be served, got {served:?}"
        );
        assert!(
            held(&xray, "us-east-1", &name).await.is_some(),
            "case {case:?}: expected the served put to store the policy"
        );
        // One policy at a time: the account holds at most five.
        let removed = xray.call(DELETE, &json!({ "PolicyName": name })).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: expected the row's policy to be removed, got {removed:?}"
        );
    }
}

// =============================================================================
// 7. What each refusal of these calls SAYS
// =============================================================================

#[tokio::test]
async fn the_revision_conflict_refusals_name_the_policy_in_each_call_s_own_words() {
    let xray = Xray::new();
    let document = grant("arn:aws:iam::111111111111:root", "xray:PutTraceSegments");
    // The names differ along what a `PolicyName` may be (`@length` 1..128, `@pattern`
    // ^[\w+=,.@-]+$): the variable part of every sentence below is the REQUEST's own
    // name, so one name is no more the template than another.
    let names: [&str; 4] = ["a", "conflict.policy", "Order_66=yes", &"n".repeat(128)];

    for name in names {
        let created = xray
            .call(PUT, &json!({ "PolicyName": name, "PolicyDocument": document }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: expected the first put to be served, got {created:?}"
        );
        // Advance the revision, so the one the caller read is no longer in force.
        let advanced = xray
            .call(
                PUT,
                &json!({
                    "PolicyName": name,
                    "PolicyDocument": document,
                    "PolicyRevisionId": "1"
                }),
            )
            .await;
        assert_eq!(
            advanced.status, 200,
            "case {name:?}: expected the second put to be served, got {advanced:?}"
        );

        // (case, the call, the revision it states, the sentence it is refused with)
        let rows: Vec<(&str, &str, &str, String)> = vec![
            (
                "a put pinning a revision that has passed",
                PUT,
                "1",
                format!("Another concurrent request has modified the resource policy {name}"),
            ),
            (
                "a put pinning a revision nothing minted",
                PUT,
                "77",
                format!("Another concurrent request has modified the resource policy {name}"),
            ),
            (
                "a put stating the create-only revision of a name already held",
                PUT,
                "0",
                format!("Another concurrent request has modified the resource policy {name}"),
            ),
            (
                "a delete pinning a revision that has passed",
                DELETE,
                "1",
                format!(
                    "Another concurrent request has modified or deleted the resource policy {name}"
                ),
            ),
            (
                "a delete stating the create-only revision",
                DELETE,
                "0",
                format!(
                    "Another concurrent request has modified or deleted the resource policy {name}"
                ),
            ),
        ];

        for (case, path, revision, expected) in rows {
            let mut request = json!({ "PolicyName": name, "PolicyRevisionId": revision });
            if path == PUT {
                request["PolicyDocument"] = json!(document);
            }
            let refused = xray.call(path, &request).await;
            assert_eq!(
                refused.status, 400,
                "case {case:?} for {name:?}: expected HTTP 400, got {refused:?}"
            );
            assert_eq!(
                refused_as(&refused),
                "InvalidPolicyRevisionIdException",
                "case {case:?} for {name:?}: expected InvalidPolicyRevisionIdException, got \
                 {refused:?}"
            );
            assert_eq!(
                refused.message(),
                Some(expected.as_str()),
                "case {case:?} for {name:?}: expected {expected:?}, got {:?}",
                refused.message()
            );
        }

        // The policy is still there, and deleting it frees the account's quota for the
        // next name.
        let removed = xray.call(DELETE, &json!({ "PolicyName": name })).await;
        assert_eq!(
            removed.status, 200,
            "case {name:?}: expected the delete to be served, got {removed:?}"
        );

        // A delete that PINS a revision for a name the account no longer holds pinned a
        // revision that is in force nowhere, which is the same lost optimistic lock: the
        // policy was modified or deleted under the caller, so it is refused in that
        // class's words rather than as a bad parameter — whichever revision it names.
        for pinned in ["0", "1", "77"] {
            let lost = xray
                .call(
                    DELETE,
                    &json!({ "PolicyName": name, "PolicyRevisionId": pinned }),
                )
                .await;
            assert_eq!(
                lost.status, 400,
                "case {pinned:?} for {name:?}: expected HTTP 400, got {lost:?}"
            );
            assert_eq!(
                refused_as(&lost),
                "InvalidPolicyRevisionIdException",
                "case {pinned:?} for {name:?}: expected InvalidPolicyRevisionIdException, got \
                 {lost:?}"
            );
            let expected =
                format!("Another concurrent request has modified or deleted the resource policy {name}");
            assert_eq!(
                lost.message(),
                Some(expected.as_str()),
                "case {pinned:?} for {name:?}: expected {expected:?}, got {:?}",
                lost.message()
            );
        }

        // And a delete that pins NO revision names nothing the call could remove, which
        // is this call's missing-parameter class.
        let absent = xray.call(DELETE, &json!({ "PolicyName": name })).await;
        assert_eq!(
            refused_as(&absent),
            "InvalidRequestException",
            "case {name:?}: expected InvalidRequestException, got {absent:?}"
        );
        assert_eq!(
            absent.message(),
            Some(format!("The resource policy {name} does not exist.").as_str()),
            "case {name:?}: expected the absent-policy sentence, got {absent:?}"
        );
    }
}

#[tokio::test]
async fn the_lockout_refusal_states_the_one_sentence_of_its_class() {
    let xray = Xray::new();
    // The sentence is FIXED text — the class is about the caller of this very request, so
    // nothing of the request appears in it — which is what these rows assert: two
    // different policy names, and two documents that reach the refusal by different
    // spellings, are refused with ONE sentence.
    let expected = "The new resource policy will not allow the caller of this request to call \
                    PutResourcePolicy in the future.";
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "a wildcard deny",
            "lockout.wildcard",
            statement("Deny", "Principal", json!("*"), "xray:*", "*"),
        ),
        (
            "a deny naming the caller",
            "lockout_caller",
            statement(
                "Deny",
                "Principal",
                json!({ "AWS": caller_arn() }),
                "xray:PutResourcePolicy",
                "*",
            ),
        ),
    ];

    for (case, name, document) in rows {
        let refused = xray
            .call(PUT, &json!({ "PolicyName": name, "PolicyDocument": document }))
            .await;
        assert_eq!(
            refused_as(&refused),
            "LockoutPreventionException",
            "case {case:?}: expected LockoutPreventionException, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            Some(expected),
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.message()
        );
    }
}
