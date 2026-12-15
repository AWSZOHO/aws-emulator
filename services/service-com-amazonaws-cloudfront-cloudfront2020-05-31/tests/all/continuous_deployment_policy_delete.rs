// SPDX-License-Identifier: CC0-1.0

//! `DeleteContinuousDeploymentPolicy` end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. The rules under test are the ones CloudFront states for this operation
//! ("Deletes a continuous deployment policy. You cannot delete a continuous deployment
//! policy that's attached to a primary distribution. First update your distribution to
//! remove the continuous deployment policy, then you can delete the policy"):
//!
//! * an accepted delete answers HTTP 204 with no body and REMOVES the record: the id
//!   afterwards names no policy, the listing no longer carries it, and the staging
//!   distribution domain names it held are free for a later create to claim;
//! * an `If-Match` that names no version of the policy — absent, carrying no version token
//!   at all, or carrying a well-formed token the policy has never STOOD AT — is "missing or
//!   not valid for the resource" (HTTP 400 `InvalidIfMatchVersion`): the FORM of the header
//!   is a property of the request, so a header no version could make usable is answered
//!   before the id is resolved, and so is a header for an id that is not even in the shape a
//!   policy id takes, which names no policy for any version to belong to;
//! * an `If-Match` that carries a version token the policy HAS stood at and moved past is the
//!   precondition this delete did not meet (HTTP 412 `PreconditionFailed`), worded as this
//!   surface words a failed precondition; the current token is accepted bare, quoted or weak;
//! * a policy a distribution still names through its `ContinuousDeploymentPolicyId` is
//!   `ContinuousDeploymentPolicyInUse` (HTTP 409) and stays readable until the distribution
//!   is updated to drop it, after which the same delete lands;
//! * a well-formed policy id no stored policy holds is `NoSuchContinuousDeploymentPolicy`
//!   (HTTP 404), and every refused delete leaves the policy and its version token exactly as
//!   they were.
//!
//! The rows differ along everything these rules generalise over: how many staging
//! distribution domain names a policy names, whether it is enabled, which of the two traffic
//! configurations it carries (and whether it carries one at all), the form the `If-Match`
//! header takes, whether the token it carries is one this policy has stood at, and the shape
//! of an id no policy holds. The configuration table and its XML writer are the crate's own,
//! in `continuous_deployment_policies.rs`; the recorded case is one row.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    CONTINUOUS_DEPLOYMENT_POLICY_IN_USE_MESSAGE, NO_SUCH_CONTINUOUS_DEPLOYMENT_POLICY_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::continuous_deployment_policies::{create_policy, get_policy, policy_table, staged,
    Policy};
use crate::continuous_deployment_policy_update::update_policy;
use crate::distribution_lifecycle::{
    call, config, create_distribution, emulator, update_distribution, Answer, API_VERSION,
};

// ---------------------------------------------------------------------------
// Calling the delete
// ---------------------------------------------------------------------------

/// The sentence `InvalidIfMatchVersion` carries, spelled out here rather than taken from the
/// crate, so a reworded refusal fails this suite.
const INVALID_IF_MATCH_SENTENCE: &str = "The If-Match version is missing or not valid for the resource.";

/// The sentence this surface words a failed precondition with \u2014 the OPERATION-level form of
/// the one condition, spelled out here for the same reason.
const PRECONDITION_FAILED_SENTENCE: &str =
    "The request failed because it didn't meet the preconditions for this operation.";

/// `DELETE /2020-05-31/continuous-deployment-policy/{Id}` with the `If-Match` header
/// `if_match` (left off entirely when `None`). The operation binds no payload.
async fn delete_policy(router: &MultiServiceRouter, id: &str, if_match: Option<&str>) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/{API_VERSION}/continuous-deployment-policy/{id}"),
        None,
        if_match,
    )
    .await
}

/// Create `policy` and report the id and version token the create minted.
async fn seed(router: &MultiServiceRouter, policy: &Policy) -> (String, String) {
    let created = create_policy(router, &policy.xml()).await;
    assert_eq!(
        created.status, 201,
        "case {}: expected HTTP 201 from the create, got {} with {}",
        policy.case, created.status, created.raw
    );
    let id = created
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string();
    let etag = created.header("etag").to_string();
    (id, etag)
}

/// Assert the policy `id` names is still readable at `etag`, carrying `policy`'s
/// configuration — what a refused delete has to leave behind.
async fn assert_still_stored(
    router: &MultiServiceRouter,
    id: &str,
    policy: &Policy,
    etag: &str,
    context: &str,
) {
    let case = policy.case;
    let fetched = get_policy(router, id).await;
    assert_eq!(
        fetched.status, 200,
        "case {case} ({context}): expected the refused delete to leave the policy readable, got \
         {} with {}",
        fetched.status, fetched.raw
    );
    let config = fetched
        .root()
        .at("ContinuousDeploymentPolicyConfig")
        .unwrap_or_else(|| {
            panic!(
                "case {case} ({context}): the read carries no ContinuousDeploymentPolicyConfig: {}",
                fetched.raw
            )
        });
    policy.assert_matches(config, context);
    assert_eq!(
        fetched.header("etag"),
        etag,
        "case {case} ({context}): expected the stored version token {etag}, got {:?}",
        fetched.header("etag")
    );
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// An accepted delete answers 204 with no body and removes the record: the id afterwards
/// names no policy, and the staging distribution domain names the policy held are free, so a
/// create that claims the same ones is accepted again.
///
/// Asserted over the whole configuration table, and over each form the current version token
/// takes in the header (bare, quoted, weak).
#[tokio::test]
async fn an_accepted_delete_removes_the_policy() {
    let router = emulator();

    for (index, policy) in staged(&router, "delete", policy_table()).await.iter().enumerate() {
        let case = policy.case;
        let form = ["{token}", "\"{token}\"", "W/\"{token}\""][index % 3];
        let (id, etag) = seed(&router, policy).await;

        let deleted = delete_policy(&router, &id, Some(&form.replace("{token}", &etag))).await;
        assert_eq!(
            deleted.status, 204,
            "case {case} (If-Match as {form}): expected HTTP 204, got {} with {}",
            deleted.status, deleted.raw
        );
        assert!(
            deleted.raw.trim().is_empty(),
            "case {case}: expected no body from the delete, got {}",
            deleted.raw
        );

        // Gone means gone: the id names no policy, and a second delete of it is the
        // modelled 404 rather than another 204 — the id is still in the shape a policy id
        // takes, so it is addressable and what the refusal reports is the absent policy.
        let read = get_policy(&router, &id).await;
        assert_eq!(
            read.status, 404,
            "case {case}: expected the deleted policy to be gone, got {} with {}",
            read.status, read.raw
        );
        let again = delete_policy(&router, &id, Some(&etag)).await;
        assert_eq!(
            again.status, 404,
            "case {case}: expected a second delete to report 404, got {} with {}",
            again.status, again.raw
        );
        assert_eq!(
            again.error_code(),
            "NoSuchContinuousDeploymentPolicy",
            "case {case}: expected NoSuchContinuousDeploymentPolicy, got {}",
            again.raw
        );

        // The staging distribution domain names the policy claimed are free again: the one
        // policy per staging distribution rule no longer counts the deleted record.
        let (reclaimed_id, _) = seed(&router, policy).await;
        assert_ne!(
            reclaimed_id, id,
            "case {case}: expected the re-create to mint a fresh id, got {reclaimed_id} again"
        );
    }
}

/// An `If-Match` the policy's version cannot satisfy is refused and removes nothing: the
/// header has to carry THIS policy's current version. A header that names no version of this
/// policy — absent, carrying no version token at all, or carrying a well-formed token the
/// policy has never stood at — is `InvalidIfMatchVersion` (HTTP 400), "the If-Match version is
/// missing or not valid for the resource", while one carrying a token the policy HAS stood at
/// and moved past is the precondition the delete did not meet, `PreconditionFailed` (HTTP
/// 412) under the sentence this surface words that condition with. A header no version could
/// make usable is answered even for an id no policy holds, since the FORM of the header is the
/// REQUEST's; a usable one is answered on the id, which is addressable as long as it is in the
/// shape a policy id takes.
#[tokio::test]
async fn an_if_match_the_policy_cannot_satisfy_is_refused() {
    let router = emulator();
    let table = staged(&router, "deleteifm", policy_table()).await;
    let subject = &table[0];
    let other = &table[1];

    let (_, other_etag) = seed(&router, other).await;
    let (id, etag) = seed(&router, subject).await;

    // Each row: the header, whether the value is a version TOKEN at all — which decides whether
    // an id no policy holds is answered on the header or on the id — and whether it is a token
    // the policy under test has STOOD AT, which decides which refusal the policy that EXISTS
    // answers with.
    let rows: [(&str, Option<String>, bool, bool); 6] = [
        ("no If-Match at all", None, false, false),
        (
            "an If-Match that is no version token",
            Some("not-a-version".to_string()),
            false,
            false,
        ),
        ("an empty If-Match", Some(String::new()), false, false),
        (
            "an If-Match carrying a lowercase token",
            Some(etag.to_lowercase()),
            false,
            false,
        ),
        (
            "a version token that is another policy's",
            Some(other_etag.clone()),
            true,
            false,
        ),
        (
            "a well-formed token this service never minted",
            Some("E1Z2Y3X4W5V6U7".to_string()),
            true,
            false,
        ),
    ];

    for (case, if_match, usable_form, held_by_this_policy) in &rows {
        // A token this policy has stood at and moved past is the precondition it did not meet;
        // a header that names no version of this policy at all — whatever its form — is the
        // version that is not valid for the resource.
        let (expected_status, expected_code, expected_message) = if *held_by_this_policy {
            (412, "PreconditionFailed", PRECONDITION_FAILED_SENTENCE)
        } else {
            (400, "InvalidIfMatchVersion", INVALID_IF_MATCH_SENTENCE)
        };
        let answer = delete_policy(&router, &id, if_match.as_deref()).await;
        assert_eq!(
            answer.status, expected_status,
            "case {case}: expected HTTP {expected_status}, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            expected_code,
            "case {case}: expected {expected_code}, got {}",
            answer.raw
        );
        assert_eq!(
            answer.root().find_text("Message").unwrap_or_default(),
            expected_message,
            "case {case}: expected the sentence this refusal carries, got {}",
            answer.raw
        );
        assert_still_stored(&router, &id, subject, &etag, case).await;

        // The same header against a well-formed policy id no policy holds: a form no
        // version could make usable is answered on the header, a usable one on the id —
        // which is what a caller deleting an unknown policy with a bogus version is told.
        let unknown = delete_policy(
            &router,
            "00000000-0000-0000-0000-000000000000",
            if_match.as_deref(),
        )
        .await;
        let (expected_status, expected_code) = if *usable_form {
            (404, "NoSuchContinuousDeploymentPolicy")
        } else {
            (400, "InvalidIfMatchVersion")
        };
        assert_eq!(
            unknown.status, expected_status,
            "case {case} on an unknown id: expected HTTP {expected_status}, got {} with {}",
            unknown.status, unknown.raw
        );
        assert_eq!(
            unknown.error_code(),
            expected_code,
            "case {case} on an unknown id: expected {expected_code}, got {}",
            unknown.raw
        );
    }

    // The policy's own current token deletes it.
    let deleted = delete_policy(&router, &id, Some(&etag)).await;
    assert_eq!(
        deleted.status, 204,
        "case the current token: expected HTTP 204, got {} with {}",
        deleted.status, deleted.raw
    );
}

/// A policy a distribution still names cannot be deleted: the delete is refused with
/// `ContinuousDeploymentPolicyInUse` (HTTP 409) and the sentence that condition carries, the
/// policy stays readable at its version, and the same delete lands once the distribution is
/// updated to drop the policy. The distribution outlives the policy.
#[tokio::test]
async fn a_policy_a_distribution_names_cannot_be_deleted() {
    let router = emulator();
    let table = staged(&router, "deleteinuse", policy_table()).await;

    for (index, policy) in table.iter().enumerate().take(3) {
        let case = policy.case;
        let (id, etag) = seed(&router, policy).await;

        let row = config("in-use", &format!("ref-cdp-delete-{index}"));
        let created = create_distribution(&router, &row.xml()).await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected HTTP 201 from CreateDistribution, got {} with {}",
            created.status, created.raw
        );
        let distribution_id = created
            .root()
            .text_at("Id")
            .unwrap_or_default()
            .to_string();
        let distribution_etag = created.header("etag").to_string();

        // `ContinuousDeploymentPolicyId` is the member a primary distribution attaches a
        // policy through, declared after the ones the row's document states.
        let attached = update_distribution(
            &router,
            &distribution_id,
            &row.update_xml().replace(
                "</DistributionConfig>",
                &format!(
                    "<ContinuousDeploymentPolicyId>{id}</ContinuousDeploymentPolicyId>\
                     </DistributionConfig>"
                ),
            ),
            Some(&distribution_etag),
        )
        .await;
        assert_eq!(
            attached.status, 200,
            "case {case}: expected HTTP 200 attaching the policy, got {} with {}",
            attached.status, attached.raw
        );
        let attached_etag = attached.header("etag").to_string();

        let refused = delete_policy(&router, &id, Some(&etag)).await;
        assert_eq!(
            refused.status, 409,
            "case {case}: expected HTTP 409 while the distribution names the policy, got {} with \
             {}",
            refused.status, refused.raw
        );
        assert_eq!(
            refused.error_code(),
            "ContinuousDeploymentPolicyInUse",
            "case {case}: expected ContinuousDeploymentPolicyInUse, got {}",
            refused.raw
        );
        assert_eq!(
            refused.root().find_text("Message").unwrap_or_default(),
            CONTINUOUS_DEPLOYMENT_POLICY_IN_USE_MESSAGE,
            "case {case}: expected the modelled in-use sentence, got {}",
            refused.raw
        );
        assert_still_stored(&router, &id, policy, &etag, "while in use").await;

        // Dropping the policy from the distribution clears the way, and the same delete
        // then lands.
        let detached = update_distribution(
            &router,
            &distribution_id,
            &row.update_xml(),
            Some(&attached_etag),
        )
        .await;
        assert_eq!(
            detached.status, 200,
            "case {case}: expected HTTP 200 detaching the policy, got {} with {}",
            detached.status, detached.raw
        );
        let deleted = delete_policy(&router, &id, Some(&etag)).await;
        assert_eq!(
            deleted.status, 204,
            "case {case}: expected HTTP 204 once detached, got {} with {}",
            deleted.status, deleted.raw
        );
        assert_eq!(
            get_policy(&router, &id).await.status,
            404,
            "case {case}: expected the deleted policy to be gone"
        );
    }
}

/// An id no stored policy holds is `NoSuchContinuousDeploymentPolicy` (HTTP 404) with the
/// modelled sentence on the READ, whatever shape the id takes. The DELETE of the same id
/// answers on the `If-Match` where the id is not even in the shape a policy id takes — such
/// an id names no policy for any version to belong to — and on the absent policy where it
/// is. The policy that does exist is untouched either way.
#[tokio::test]
async fn an_id_no_policy_holds_is_refused() {
    let router = emulator();
    let table = staged(&router, "deleteabsent", policy_table()).await;
    let present = &table[0];
    let (id, etag) = seed(&router, present).await;

    let mut flipped: Vec<char> = id.chars().collect();
    let last = flipped.len() - 1;
    flipped[last] = if flipped[last] == 'a' { 'b' } else { 'a' };
    let rows: [(&str, String, u16, &str); 4] = [
        (
            "a UUID never minted",
            "00000000-0000-0000-0000-000000000000".to_string(),
            404,
            "NoSuchContinuousDeploymentPolicy",
        ),
        (
            "the existing id with one character changed",
            flipped.into_iter().collect(),
            404,
            "NoSuchContinuousDeploymentPolicy",
        ),
        (
            "the existing id in upper case",
            id.to_uppercase(),
            400,
            "InvalidIfMatchVersion",
        ),
        (
            "a token that is no UUID",
            "not-a-policy-id".to_string(),
            400,
            "InvalidIfMatchVersion",
        ),
    ];

    for (case, candidate, delete_status, delete_code) in &rows {
        let read = get_policy(&router, candidate).await;
        assert_eq!(
            read.status, 404,
            "case {case}: expected HTTP 404 for {candidate:?}, got {} with {}",
            read.status, read.raw
        );
        assert_eq!(
            read.error_code(),
            "NoSuchContinuousDeploymentPolicy",
            "case {case}: expected NoSuchContinuousDeploymentPolicy for {candidate:?}, got {}",
            read.raw
        );
        assert_eq!(
            read.root().find_text("Message").unwrap_or_default(),
            NO_SUCH_CONTINUOUS_DEPLOYMENT_POLICY_MESSAGE,
            "case {case}: expected the modelled message, got {}",
            read.raw
        );

        let answer = delete_policy(&router, candidate, Some(&etag)).await;
        assert_eq!(
            answer.status, *delete_status,
            "case {case}: expected HTTP {delete_status} from the delete of {candidate:?}, got \
             {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            *delete_code,
            "case {case}: expected {delete_code} for {candidate:?}, got {}",
            answer.raw
        );
    }

    assert_still_stored(&router, &id, present, &etag, "after the refusals").await;
}

/// WHICH versions a submitted token resolves against: a conditional call on a policy is the
/// failed precondition ONLY for a token this policy has stood at and moved past, and the
/// version that is "missing or not valid for the resource" for every well-formed token it has
/// never stood at — another policy's, live or superseded, and one nothing ever minted. The same
/// split answers both mutations of the policy, since it is the resource's version history that
/// decides it rather than the operation, and every refusal leaves the policy readable at the
/// version it really stands at.
///
/// The rows span what the rule generalises over: how far back in this policy's own history the
/// token sits (the create's token and the first update's), the form it is carried in (bare,
/// quoted, weak), whose version it is (this policy's, another policy's current one, another
/// policy's superseded one) and well-formed tokens nothing minted at all.
#[tokio::test]
async fn a_token_the_policy_never_stood_at_is_not_a_failed_precondition() {
    let router = emulator();
    let table = staged(&router, "deletehistory", policy_table()).await;
    let subject = &table[0];
    let other = &table[1];

    // Another policy of the account, updated once so it too has a superseded token: a token
    // this service really minted, for a policy that is not the one under test.
    let (other_id, other_created_etag) = seed(&router, other).await;
    let other_moved = update_policy(&router, &other_id, &other.xml(), Some(&other_created_etag)).await;
    assert_eq!(
        other_moved.status, 200,
        "case the other policy's update: expected HTTP 200, got {} with {}",
        other_moved.status, other_moved.raw
    );
    let other_current_etag = other_moved.header("etag").to_string();

    // The policy under test, updated twice: it has STOOD AT three tokens, two of which it has
    // moved past.
    let (id, created_etag) = seed(&router, subject).await;
    let first = update_policy(&router, &id, &subject.xml(), Some(&created_etag)).await;
    assert_eq!(
        first.status, 200,
        "case the first update: expected HTTP 200, got {} with {}",
        first.status, first.raw
    );
    let first_etag = first.header("etag").to_string();
    let second = update_policy(&router, &id, &subject.xml(), Some(&first_etag)).await;
    assert_eq!(
        second.status, 200,
        "case the second update: expected HTTP 200, got {} with {}",
        second.status, second.raw
    );
    let current_etag = second.header("etag").to_string();

    // Each row: the token the header carries, and whether it is one THIS policy has stood at.
    let rows: [(&str, String, bool); 8] = [
        (
            "the token this policy's create handed back",
            created_etag.clone(),
            true,
        ),
        (
            "the token this policy's first update minted",
            first_etag.clone(),
            true,
        ),
        (
            "that superseded token quoted as an entity tag",
            format!("\"{first_etag}\""),
            true,
        ),
        (
            "that superseded token under weak comparison",
            format!("W/\"{first_etag}\""),
            true,
        ),
        (
            "another policy's current token",
            other_current_etag.clone(),
            false,
        ),
        (
            "another policy's superseded token",
            other_created_etag.clone(),
            false,
        ),
        (
            "a well-formed token this service never minted",
            "E000000000000A".to_string(),
            false,
        ),
        (
            "another well-formed token this service never minted",
            "E1Z2Y3X4W5V6U7".to_string(),
            false,
        ),
    ];

    for (case, token, stood_at) in &rows {
        let (expected_status, expected_code, expected_message) = if *stood_at {
            (412, "PreconditionFailed", PRECONDITION_FAILED_SENTENCE)
        } else {
            (400, "InvalidIfMatchVersion", INVALID_IF_MATCH_SENTENCE)
        };
        for (operation, answer) in [
            (
                "UpdateContinuousDeploymentPolicy",
                update_policy(&router, &id, &subject.xml(), Some(token)).await,
            ),
            (
                "DeleteContinuousDeploymentPolicy",
                delete_policy(&router, &id, Some(token)).await,
            ),
        ] {
            let case = format!("{operation} with {case}");
            assert_eq!(
                answer.status, expected_status,
                "case {case}: expected HTTP {expected_status}, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                expected_code,
                "case {case}: expected {expected_code}, got {}",
                answer.raw
            );
            assert_eq!(
                answer.root().find_text("Message").unwrap_or_default(),
                expected_message,
                "case {case}: expected the sentence this refusal carries, got {}",
                answer.raw
            );
        }
        assert_still_stored(&router, &id, subject, &current_etag, case).await;
    }

    // The version the policy really stands at deletes it, and the once-valid token then names
    // no policy at all rather than a version of one: the id is addressable, so what it reports
    // is the absent policy.
    let deleted = delete_policy(&router, &id, Some(&current_etag)).await;
    assert_eq!(
        deleted.status, 204,
        "case the current token: expected HTTP 204, got {} with {}",
        deleted.status, deleted.raw
    );
    let again = delete_policy(&router, &id, Some(&current_etag)).await;
    assert_eq!(
        again.error_code(),
        "NoSuchContinuousDeploymentPolicy",
        "case the once-valid token on the dead id: expected NoSuchContinuousDeploymentPolicy, \
         got {}",
        again.raw
    );
}
