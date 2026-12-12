// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `GetIpamPolicyOrganizationTargets`, driven over `ec2Query` (README.md
//! / OPERATIONS.md "Wire protocol") together with the writers that decide what it reports
//! (`EnableIpamPolicy`, `DisableIpamPolicy`, `DeleteIpamPolicy`).
//!
//! The rules under test:
//!
//! * `GetIpamPolicyOrganizationTargets` REPORTS, out of the store, the Amazon Web Services
//!   Organizations targets the policy the request names is applied to — the target each
//!   enablement of that policy names — and nothing else: a policy applied to the account
//!   itself, a policy the account never enabled, one whose enablement has been disabled and one
//!   on its way out are each reported as applied to no Organizations target rather than
//!   refused. The report writes nothing, so repeating it answers the same.
//! * The report is narrowed by the filters the request names, and a filter name it does not
//!   resolve is refused rather than answered as an empty set.
//! * It reads the `IpamPolicyId`'s own FORM first — an id outside the form this service issues
//!   is `InvalidIpamPolicyId.Malformed` before any lookup, and a well-formed id the account
//!   holds no policy for is `InvalidIpamPolicyId.NotFound` — answers `DryRun` with
//!   `DryRunOperation`, and refuses a `NextToken` it did not issue.
//! * `MaxResults` bounds the page, and a page nothing follows carries no `NextToken`.
//!
//! Each table row is a distinct input along what those rules generalise over: which kind of
//! Organizations entity the enablement names (none, an organization, a root, an organizational
//! unit, a member account), which Region and which IPAM the policy belongs to, which policy of
//! the account the request names, which filter values narrow the report, which part of an id is
//! outside the issued form, and which page size is asked for.

use ec2::ops::types::{IpamPolicy, Tag};
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, IPAM_POLICY_STATE_CREATE_COMPLETE,
    encode_page_token,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, filters};

/// The operation under test.
const ACTION: &str = "GetIpamPolicyOrganizationTargets";

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The HTTP status EC2 answers `DryRunOperation` with.
const DRY_RUN_STATUS: u16 = 412;

/// The IPAM the seeded policies belong to by default.
const IPAM_ID: &str = "ipam-0123456789abcdef0";

/// A well-formed `IpamPolicyId` in the long (17 hexadecimal digit) form that the account holds
/// no policy for: this store mints ids from a monotonic counter, so an id from the top of the
/// hexadecimal range cannot collide with one a seeded policy was given.
const UNKNOWN_POLICY_ID: &str = "ipam-policy-0ffffffffffffffff";

/// The one filter name this report resolves: the `OrganizationTargetId` of the target it
/// reports, in the kebab-case EC2 spells a member of a reported resource as.
const TARGET_FILTER: &str = "organization-target-id";

/// One call of `action` signed for the Region above.
async fn invoke(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// The form fields a policy-naming request carries: the `IpamPolicyId`, the
/// `OrganizationTargetId` when one is named, plus `extra` fields.
fn policy_params(
    policy_id: &str,
    organization_target_id: Option<&str>,
    extra: &[(&str, &str)],
) -> Vec<(String, String)> {
    let mut params = vec![("IpamPolicyId".to_string(), policy_id.to_string())];
    if let Some(target) = organization_target_id {
        params.push(("OrganizationTargetId".to_string(), target.to_string()));
    }
    params.extend(
        extra
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string())),
    );
    params
}

/// Seed one IPAM policy in service, and answer the id this service minted for it. The account
/// holds no policy until something stores one, so every row starts by seeding the policies it
/// names.
fn seed_policy(engine: &engine::InMemoryEngine, ipam_id: &str, region: &str) -> String {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    guard
        .insert_ipam_policy(ec2::state::IpamPolicyRecord::in_state(
            IpamPolicy {
                ipam_id: Some(ipam_id.to_string()),
                ipam_policy_region: Some(region.to_string()),
                tags: Some(vec![Tag {
                    key: Some("Name".to_string()),
                    value: Some("public-ipv4".to_string()),
                }]),
                ..Default::default()
            },
            IPAM_POLICY_STATE_CREATE_COMPLETE,
        ))
        .expect("the store holds the seeded policy")
}

/// Enable `policy_id` for `target`, asserting the write itself succeeded — the one writer that
/// applies a policy to an Organizations entity.
async fn enable(
    router: &MultiServiceRouter,
    case: &str,
    policy_id: &str,
    target: Option<&str>,
) {
    let (status, body) = invoke(
        router,
        "EnableIpamPolicy",
        &policy_params(policy_id, target, &[]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the enablement the row starts from must be made, got {status} with body \
         {body}"
    );
}

/// The Organizations target ids `GetIpamPolicyOrganizationTargets` reports for `policy_id` with
/// `extra` form fields beside it, asserting the report itself succeeded. Answers the ids and the
/// body, so a row can also assert on what the envelope did NOT carry.
async fn report(
    router: &MultiServiceRouter,
    case: &str,
    policy_id: &str,
    extra: &[(String, String)],
) -> (Vec<String>, String) {
    let mut params = vec![("IpamPolicyId".to_string(), policy_id.to_string())];
    params.extend(extra.iter().cloned());
    let (status, body) = invoke(router, ACTION, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {ACTION}, got {status} with body {body}"
    );
    (elements(&body, "organizationTargetId"), body)
}

/// What the account's enablement is right now, read straight out of the store: the policy id and
/// the Organizations target it was enabled for. The "writes nothing" assertions compare it.
fn stored_enablement(engine: &engine::InMemoryEngine) -> Option<(String, Option<String>)> {
    engine
        .state::<Ec2State>()
        .lock()
        .enabled_ipam_policy()
        .map(|record| {
            (
                record.ipam_policy_id.clone(),
                record.organization_target_id.clone(),
            )
        })
}

/// One enablement to make: a distinct input along the kinds of Organizations entity a policy can
/// be applied to, and the Region and IPAM the policy itself belongs to.
struct Row {
    /// What this row is called in a failure message.
    case: &'static str,
    /// The `OrganizationTargetId` the enable names, or `None` for the account itself.
    target: Option<&'static str>,
    /// The target ids the report must answer for that policy.
    expected: &'static [&'static str],
    /// The IPAM the policy belongs to.
    ipam_id: &'static str,
    /// The Region the policy is in.
    region: &'static str,
}

/// The enablements the rules are asserted over: one the account made for itself, and one for
/// each kind of Organizations entity a policy can be applied to — a whole organization, its
/// root, an organizational unit and a single member account.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "applied to the account itself, naming no Organizations target",
            target: None,
            expected: &[],
            ipam_id: IPAM_ID,
            region: REGION,
        },
        Row {
            case: "applied to a whole organization",
            target: Some("o-abcde12345"),
            expected: &["o-abcde12345"],
            ipam_id: IPAM_ID,
            region: "eu-west-2",
        },
        Row {
            case: "applied to an organization root",
            target: Some("r-ab12"),
            expected: &["r-ab12"],
            ipam_id: "ipam-00000000000000abc",
            region: "eu-central-1",
        },
        Row {
            case: "applied to an organizational unit",
            target: Some("ou-abcd-11112222"),
            expected: &["ou-abcd-11112222"],
            ipam_id: "ipam-00000000000000abc",
            region: "ap-southeast-1",
        },
        Row {
            case: "applied to a single member account",
            target: Some("123456789012"),
            expected: &["123456789012"],
            ipam_id: IPAM_ID,
            region: "us-west-2",
        },
    ]
}

/// The report answers the Organizations target the policy's enablement names, for THAT policy
/// only, and stops answering it once the enablement is disabled. A pure report: reading it twice
/// answers the same and the store's enablement is untouched.
#[tokio::test]
async fn the_organizations_target_of_an_enablement_is_reported_for_the_policy_it_names() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let policy_id = seed_policy(&engine, row.ipam_id, row.region);
        // A control policy the account holds beside the one it enables, so the report is
        // checked to answer only for the policy the request names.
        let control_id = seed_policy(&engine, IPAM_ID, REGION);
        assert_ne!(
            control_id, policy_id,
            "case {case:?}: the control policy must be a second policy of the account"
        );

        // A policy the account has not enabled at all is applied to no Organizations target,
        // and is reported rather than refused.
        let (reported, _) = report(&router, case, &policy_id, &[]).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a policy the account never enabled is applied to no target, got \
             {reported:?}"
        );

        enable(&router, case, &policy_id, row.target).await;

        // The round trip: the report reads back exactly the target the enable stored.
        let expected = super::ec2_query::owned(row.expected);
        let (reported, body) = report(&router, case, &policy_id, &[]).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the enablement's targets {expected:?}, got {reported:?} \
             from body {body}"
        );
        // Nothing follows the page, so the envelope carries no token to resume from.
        assert_eq!(
            element(&body, "nextToken"),
            None,
            "case {case:?}: a page nothing follows carries no nextToken, got {body}"
        );
        // A REPORT: reading it again answers the same, and the store still holds the one
        // enablement the enable made.
        let (again, _) = report(&router, case, &policy_id, &[]).await;
        assert_eq!(
            again, reported,
            "case {case:?}: a second report must answer the same, got {again:?}"
        );
        assert_eq!(
            stored_enablement(&engine),
            Some((policy_id.clone(), row.target.map(str::to_string))),
            "case {case:?}: a report must change no enablement"
        );

        // The enablement is of ONE policy, so another policy of the account is applied to no
        // target by it.
        let (control, _) = report(&router, case, &control_id, &[]).await;
        assert!(
            control.is_empty(),
            "case {case:?}: the enablement of another policy must apply this one to no target, \
             got {control:?}"
        );

        // Disabling the enablement leaves the policy applied to no Organizations target.
        let (status, body) = invoke(
            &router,
            "DisableIpamPolicy",
            &policy_params(&policy_id, row.target, &[]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DisableIpamPolicy, got {status} with body \
             {body}"
        );
        let (reported, _) = report(&router, case, &policy_id, &[]).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a disabled policy is applied to no target, got {reported:?}"
        );
    }
}

/// The report is narrowed by the filters the request names: a value the target carries selects
/// it, any other value selects nothing, and several values of one filter are read as
/// alternatives.
#[tokio::test]
async fn the_report_is_narrowed_by_the_filter_values_the_request_names() {
    // The target every row's policy is applied to, and a value no target of it carries.
    const HELD_TARGET: &str = "ou-abcd-11112222";
    const OTHER_TARGET: &str = "o-abcde12345";

    for (case, values, expected) in [
        ("the target's own id", &[HELD_TARGET][..], &[HELD_TARGET][..]),
        ("an id no target carries", &[OTHER_TARGET], &[]),
        (
            "the target's id among alternatives",
            &[OTHER_TARGET, HELD_TARGET],
            &[HELD_TARGET],
        ),
        ("no value at all", &[], &[]),
    ] {
        let (router, engine) = super::ec2_query::emulator();
        let policy_id = seed_policy(&engine, IPAM_ID, REGION);
        enable(&router, case, &policy_id, Some(HELD_TARGET)).await;

        let (reported, body) = report(
            &router,
            case,
            &policy_id,
            &filters(&[(TARGET_FILTER, values)]),
        )
        .await;
        let expected = super::ec2_query::owned(expected);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?} for the filter values {values:?}, got \
             {reported:?} from body {body}"
        );
    }
}

/// A filter name this report does not resolve is REFUSED rather than answered as an empty set, so
/// an unsupported filter can never read as "this policy is applied to nothing".
#[tokio::test]
async fn a_filter_name_the_report_does_not_resolve_is_refused() {
    for name in [
        // A member of another IPAM resource's filter vocabulary.
        "ipam-policy-id",
        // The name of the reported member spelled as the model declares it rather than as EC2
        // spells a filter.
        "OrganizationTargetId",
        // The resolved name in another case: "filter names are case-sensitive".
        "Organization-Target-Id",
        // A name of no vocabulary at all.
        "organization-target",
    ] {
        let (router, engine) = super::ec2_query::emulator();
        let policy_id = seed_policy(&engine, IPAM_ID, REGION);
        enable(&router, name, &policy_id, Some("o-abcde12345")).await;

        let mut params = vec![("IpamPolicyId".to_string(), policy_id.clone())];
        params.extend(filters(&[(name, &["o-abcde12345"])]));
        let (status, body) = invoke(&router, ACTION, &params).await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected HTTP 400 for a filter name the report does not resolve, got \
             {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValue",
            "case {name:?}: expected InvalidParameterValue, got body {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("The filter '{name}' is invalid"),
            "case {name:?}: expected the refusal to name the filter, got body {body}"
        );
    }
}

/// What one refusal row sends, and the code it must be refused with.
struct Refusal {
    /// What this row is called in a failure message.
    case: &'static str,
    /// The `IpamPolicyId` to send.
    policy_id: &'static str,
    /// The EC2 error code the request must be refused with.
    code: &'static str,
}

/// The report reads the id against the form this service ISSUES before anything else: an id
/// outside it is refused as malformed, and an id of that form naming no policy of the account as
/// not found — never as an empty set of targets.
#[tokio::test]
async fn an_unresolvable_policy_id_is_refused_rather_than_reported_as_empty() {
    // Every id below is read against the form this service issues: `<prefix>-<8 or 17 lowercase
    // hex digits>` under this resource's own prefix.
    let refusals = [
        Refusal {
            case: "a suffix of the long form under a prefix this API does not issue",
            policy_id: "ipam-pol-0000000000000000f",
            code: "InvalidIpamPolicyId.Malformed",
        },
        Refusal {
            case: "an id of another resource kind",
            policy_id: "ipam-pool-0000000000000000f",
            code: "InvalidIpamPolicyId.Malformed",
        },
        Refusal {
            case: "a suffix that is not hexadecimal",
            policy_id: "ipam-policy-0000000000000000g",
            code: "InvalidIpamPolicyId.Malformed",
        },
        Refusal {
            case: "an uppercase suffix",
            policy_id: "ipam-policy-000000000000000FF",
            code: "InvalidIpamPolicyId.Malformed",
        },
        Refusal {
            case: "a suffix of neither published length",
            policy_id: "ipam-policy-000000000",
            code: "InvalidIpamPolicyId.Malformed",
        },
        Refusal {
            case: "not an id at all",
            policy_id: "my-policy",
            code: "InvalidIpamPolicyId.Malformed",
        },
        Refusal {
            case: "a well-formed long-form id the account holds no policy for",
            policy_id: UNKNOWN_POLICY_ID,
            code: "InvalidIpamPolicyId.NotFound",
        },
        Refusal {
            case: "a well-formed short-form id the account holds no policy for",
            policy_id: "ipam-policy-0fffffff",
            code: "InvalidIpamPolicyId.NotFound",
        },
    ];

    for row in &refusals {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let held_id = seed_policy(&engine, IPAM_ID, REGION);
        enable(&router, case, &held_id, Some("o-abcde12345")).await;

        let (status, body) = invoke(&router, ACTION, &policy_params(row.policy_id, None, &[])).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            row.code,
            "case {case:?}: expected the code {expected:?}, got body {body}",
            expected = row.code,
        );
        assert_eq!(
            stored_enablement(&engine),
            Some((held_id.clone(), Some("o-abcde12345".to_string()))),
            "case {case:?}: a refused report must leave the account's enablement as it was"
        );
    }
}

/// A `DryRun` request answers the permission question with `DryRunOperation` and reports
/// nothing; an id that is not of this kind at all is still refused as malformed, because that is
/// a question about the request's own form, and a token this service did not issue is refused
/// before either.
#[tokio::test]
async fn a_dry_run_and_a_token_this_service_did_not_issue_are_answered_before_any_report() {
    for (case, policy_id, extra, expected_status, expected_code) in [
        (
            "a dry run of a policy the account holds",
            None,
            vec![("DryRun", "true")],
            DRY_RUN_STATUS,
            "DryRunOperation",
        ),
        (
            "a dry run naming a well-formed id the account holds no policy for",
            Some(UNKNOWN_POLICY_ID),
            vec![("DryRun", "true")],
            DRY_RUN_STATUS,
            "DryRunOperation",
        ),
        (
            "a dry run naming an id outside the issued form",
            Some("ipam-pol-0000000000000000f"),
            vec![("DryRun", "true")],
            400,
            "InvalidIpamPolicyId.Malformed",
        ),
        (
            "a token that is not hexadecimal at all",
            None,
            vec![("NextToken", "not-a-token")],
            400,
            "InvalidPaginationToken",
        ),
        (
            "hexadecimal text carrying no token of this service",
            None,
            vec![("NextToken", "6f2d6162636465")],
            400,
            "InvalidPaginationToken",
        ),
        (
            "a token refused before the id's own form is read",
            Some("my-policy"),
            vec![("NextToken", "not-a-token")],
            400,
            "InvalidPaginationToken",
        ),
        (
            "a token refused before the dry-run question is answered",
            None,
            vec![("NextToken", "not-a-token"), ("DryRun", "true")],
            400,
            "InvalidPaginationToken",
        ),
    ] {
        let (router, engine) = super::ec2_query::emulator();
        let held_id = seed_policy(&engine, IPAM_ID, REGION);
        enable(&router, case, &held_id, Some("o-abcde12345")).await;

        let named = policy_id.unwrap_or(held_id.as_str());
        let (status, body) = invoke(&router, ACTION, &policy_params(named, None, &extra)).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected the code {expected_code:?}, got body {body}"
        );
        assert_eq!(
            stored_enablement(&engine),
            Some((held_id.clone(), Some("o-abcde12345".to_string()))),
            "case {case:?}: a refused report must write nothing"
        );
    }
}

/// `MaxResults` bounds the page the report answers, and the cursor a token carries is where the
/// page starts: a token naming a position past every target of the policy answers an empty page
/// rather than the first one again, and no page that nothing follows carries a token.
#[tokio::test]
async fn the_page_size_bounds_the_page_and_a_cursor_past_the_last_target_answers_none() {
    // The target the policy is applied to, and two positions around it in the report's order —
    // its ids are ordered as text, so a cursor below it starts at it and one above it starts
    // past it.
    const HELD_TARGET: &str = "ou-abcd-11112222";

    for (case, extra, expected) in [
        (
            "the smallest page size the model allows",
            vec![("MaxResults".to_string(), "1".to_string())],
            vec![HELD_TARGET],
        ),
        (
            "the largest page size the model allows",
            vec![("MaxResults".to_string(), "1000".to_string())],
            vec![HELD_TARGET],
        ),
        (
            "a cursor naming a position below every target",
            vec![("NextToken".to_string(), encode_page_token("o"))],
            vec![HELD_TARGET],
        ),
        (
            "a cursor naming the target itself",
            vec![("NextToken".to_string(), encode_page_token(HELD_TARGET))],
            vec![HELD_TARGET],
        ),
        (
            "a cursor naming a position past every target",
            vec![("NextToken".to_string(), encode_page_token("p"))],
            vec![],
        ),
    ] {
        let (router, engine) = super::ec2_query::emulator();
        let policy_id = seed_policy(&engine, IPAM_ID, REGION);
        enable(&router, case, &policy_id, Some(HELD_TARGET)).await;

        let (reported, body) = report(&router, case, &policy_id, &extra).await;
        let expected = super::ec2_query::owned(&expected);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?} from body {body}"
        );
        assert_eq!(
            element(&body, "nextToken"),
            None,
            "case {case:?}: nothing follows this page, so it carries no nextToken, got {body}"
        );
    }
}

/// A policy whose deletion has been asked for is on its way out, so it is applied to no
/// Organizations entity from then on — reported as applied to none rather than refused, while the
/// policy itself still resolves.
#[tokio::test]
async fn a_policy_on_its_way_out_is_applied_to_no_organizations_target() {
    const HELD_TARGET: &str = "o-abcde12345";
    let case = "a policy whose deletion is under way";

    let (router, engine) = super::ec2_query::emulator();
    let policy_id = seed_policy(&engine, IPAM_ID, REGION);
    let kept_id = seed_policy(&engine, IPAM_ID, REGION);
    enable(&router, case, &policy_id, Some(HELD_TARGET)).await;

    let (reported, _) = report(&router, case, &policy_id, &[]).await;
    assert_eq!(
        reported,
        super::ec2_query::owned(&[HELD_TARGET]),
        "case {case:?}: the policy must be applied to the target before it is deleted, got \
         {reported:?}"
    );

    let (status, body) = invoke(
        &router,
        "DeleteIpamPolicy",
        &policy_params(&policy_id, None, &[]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteIpamPolicy, got {status} with body {body}"
    );

    let (reported, body) = report(&router, case, &policy_id, &[]).await;
    assert!(
        reported.is_empty(),
        "case {case:?}: a policy being deleted is applied to no target, got {reported:?} from \
         body {body}"
    );
    // The policy the delete did not name is untouched, and is still reported rather than
    // refused.
    let (kept, _) = report(&router, case, &kept_id, &[]).await;
    assert!(
        kept.is_empty(),
        "case {case:?}: the policy the delete did not name was never enabled, got {kept:?}"
    );
}
