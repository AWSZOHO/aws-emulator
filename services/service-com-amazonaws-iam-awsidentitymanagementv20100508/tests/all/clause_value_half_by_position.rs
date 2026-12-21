// SPDX-License-Identifier: CC0-1.0

//! WHICH half of a constraint clause states the value a request carried, end to end over the
//! awsQuery wire.
//!
//! The framework's constraint walk renders every clause as `Value '<the value>' at
//! '<member>' failed to satisfy constraint: <requirement>`. IAM states two of those halves by
//! rules of its own, and this suite is the table for both:
//!
//! 1. the VALUE half goes by the POSITION the value was reached at, not by the operation and
//!    not by the member's name: a value reached OUTSIDE every collection of the input — a
//!    member of the input itself, or one reached through the structures and unions it nests —
//!    is stated with the member and the requirement and NOTHING the request carried, while a
//!    value reached INSIDE one of the input's collections keeps the framework's own clause,
//!    the value included. One member is the exception, and it is per member rather than per
//!    position: the member a simulation names the policies to LEAVE OUT by is recorded with
//!    its value quoted, and because that value is a LIST the clause states the whole
//!    collection the request carried, each element printed under the shape its own members
//!    declare (`[PolicyIdentifier(policyArn=…), PolicyIdentifier(inlinePolicyIdentifier=\
//!    InlinePolicyIdentifierType(policyName=…, attachmentType=…, attachmentName=…)), …]`) —
//!    where the walk itself has only its own `<n> items` size summary, which no caller sent;
//! 2. a `@pattern` REQUIREMENT quotes the expression this service publishes for the member's
//!    shape: without the pair of anchors the model writes around a whole-value expression,
//!    except for the expressions AWS is recorded publishing exactly as the model declares
//!    them. What is published belongs to the SHAPE, so it is the same expression wherever a
//!    member targeting it is carried.
//!
//! Every refusal is HTTP 400 under the one code this service names an input refusal with.
//!
//! The rows differ along what the rules generalise over: which operation takes the value
//! (three operations of the outbound-signer family, a provider create, a delegation-request
//! file, a tagging write and a simulation), WHERE the value sat (a member of the input, a
//! member reached through a union and a structure, an element of a list of structures), which
//! constraint class it broke (a `@pattern`, a `@length` maximum), which published expression
//! its shape declares and whether that expression is published as the model declares it. Every
//! expression a row names comes from the model (`smithy_query(query="shape",
//! shape="accountIdType,workloadIdentityCertificateAuthorityIdType,\
//! workloadIdentityProviderNameType,tagKeyType")`), and so does every bound.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery code, `Message`). The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns; `tests/all/validation_error_clauses.rs` owns the rule
//! for the input's own members and `tests/all/nested_member_clause_wording.rs` the one for a
//! value reached inside a collection.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The ONE code this service answers every refusal of a request's input under, written out
/// rather than read from the implementation: what this suite pins is the code a client
/// branches on.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// `accountIdType`'s expression as AWS publishes it for a member: the model's `^\d{12}$`
/// without the pair of anchors it writes around a whole-value expression.
const ACCOUNT_ID_AS_PUBLISHED: &str = r"\d{12}";

/// `workloadIdentityCertificateAuthorityIdType`'s expression as AWS publishes it: exactly as
/// the model declares it, the pair included — the one expression of this model recorded in
/// that rendering.
const CERTIFICATE_AUTHORITY_ID_AS_PUBLISHED: &str = r"^[a-zA-Z0-9_-]+$";

/// `workloadIdentityProviderNameType`'s expression as AWS publishes it: the model's
/// `^[A-Za-z0-9_.-]+$` without the pair.
const PROVIDER_NAME_AS_PUBLISHED: &str = r"[A-Za-z0-9_.-]+";

/// `tagKeyType`'s expression as the MODEL declares it — the form a clause about a value
/// reached inside a collection quotes.
const TAG_KEY_AS_MODELLED: &str = r"^[\p{L}\p{Z}\p{N}_.:/=+\-@]+$";

/// The published maximum of a certificate authority's id:
/// `workloadIdentityCertificateAuthorityIdType`, len 1..256.
const MAX_CERTIFICATE_AUTHORITY_ID: usize = 256;

/// The published maximum of a simulation's exclusion list: `PolicyExclusionsListType`, len
/// 0..256 (`smithy_query(query="operation", operation="SimulatePrincipalPolicy")`).
const MAX_EXCLUSIONS: usize = 256;

/// An account id inside `accountIdType`'s published expression, for the rows whose fault is
/// the OTHER member of the same structure.
const A_WELL_FORMED_ACCOUNT_ID: &str = "000000000000";

/// A certificate authority id inside its published expression, for the rows whose fault is the
/// account id.
const A_WELL_FORMED_CERTIFICATE_AUTHORITY_ID: &str = "a1b2c3d4-5678-90ab-cdef-EXAMPLE11111";

/// The envelope AWS states one clause in.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause for a value the refusal does NOT state: the member and the requirement alone.
fn without_the_value(member: &str, requirement: &str) -> String {
    one_error(&format!(
        "Value at '{member}' failed to satisfy constraint: {requirement}"
    ))
}

/// The clause for a value the refusal DOES state: the framework's own, value half included.
fn with_the_value(value: &str, member: &str, requirement: &str) -> String {
    one_error(&format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: {requirement}"
    ))
}

/// The requirement half of a `@pattern` clause, quoting `expression`.
fn pattern_requirement(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The requirement half of a `@length` maximum.
fn length_requirement(maximum: usize) -> String {
    format!("Member must have length less than or equal to {maximum}")
}

/// A workload identity provider's ARN inside `arnType`'s published length, so a row carrying
/// one is refused for the member under test rather than for the provider.
fn provider_arn() -> String {
    format!(
        "arn:aws:iam::{}:workload-identity-provider/a-provider",
        account_id()
    )
}

/// The `OutboundSigner.X509.*` parameters of one outbound-signer call, with the account id and
/// the certificate authority id the row supplies.
fn outbound_signer(
    account_id: &str,
    certificate_authority_id: &str,
) -> Vec<(String, String)> {
    vec![
        param("WorkloadIdentityProviderArn", &provider_arn()),
        param("OutboundSigner.X509.AccountId", account_id),
        param(
            "OutboundSigner.X509.CertificateAuthorityId",
            certificate_authority_id,
        ),
    ]
}

/// One row: the case, the call to make, the whole message its refusal must carry, and the
/// value the refusal must NOT echo (`None` for a row whose clause states the value, which the
/// message assertion itself then pins).
struct ClauseRow {
    case: String,
    action: &'static str,
    params: Vec<(String, String)>,
    expected: String,
    unechoed: Option<String>,
}

/// Assert `row` is refused 400 under the one input-refusal code, with exactly the message it
/// states.
async fn assert_refused(router: &MultiServiceRouter, row: ClauseRow) {
    let ClauseRow {
        case,
        action,
        params,
        expected,
        unechoed,
    } = row;
    let (status, body) = call(router, action, &borrowed(&params)).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        VALUE_REFUSAL_CODE,
        "case {case:?}: expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
        error_code(&body)
    );
    let message = element(&body, "Message");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    if let Some(unechoed) = unechoed {
        assert!(
            !body.contains(&unechoed),
            "case {case:?}: the refusal must not echo {unechoed:?}, got {body}"
        );
    }
}

/// The rows: the same two rules over the positions, operations and constraint classes they
/// hold for.
fn rows() -> Vec<ClauseRow> {
    let over_long_authority = "a".repeat(MAX_CERTIFICATE_AUTHORITY_ID + 1);
    let mut rows = vec![
        // Reached through a UNION and the structure it carries: the account id, outside its
        // published expression three ways — a digit short, a digit too many, and digits with a
        // letter among them — on the operation that files a signer.
        ClauseRow {
            case: "an account id one digit short, on the signer create".to_string(),
            action: "CreateWorkloadIdentityProviderOutboundSigner",
            params: outbound_signer(
                "12345678901",
                A_WELL_FORMED_CERTIFICATE_AUTHORITY_ID,
            ),
            expected: without_the_value(
                "outboundSigner.x509.accountId",
                &pattern_requirement(ACCOUNT_ID_AS_PUBLISHED),
            ),
            unechoed: Some("12345678901".to_string()),
        },
        ClauseRow {
            case: "an account id one digit too many, on the signer create".to_string(),
            action: "CreateWorkloadIdentityProviderOutboundSigner",
            params: outbound_signer(
                "1234567890123",
                A_WELL_FORMED_CERTIFICATE_AUTHORITY_ID,
            ),
            expected: without_the_value(
                "outboundSigner.x509.accountId",
                &pattern_requirement(ACCOUNT_ID_AS_PUBLISHED),
            ),
            unechoed: Some("1234567890123".to_string()),
        },
        // The SAME member on another operation of the family: the rule is about where the
        // value sat, so the operation does not reach it.
        ClauseRow {
            case: "an account id carrying a letter, on the signer update".to_string(),
            action: "UpdateWorkloadIdentityProviderOutboundSigner",
            params: outbound_signer(
                "00000000000a",
                A_WELL_FORMED_CERTIFICATE_AUTHORITY_ID,
            ),
            expected: without_the_value(
                "outboundSigner.x509.accountId",
                &pattern_requirement(ACCOUNT_ID_AS_PUBLISHED),
            ),
            unechoed: Some("00000000000a".to_string()),
        },
        // The OTHER member of that structure, whose shape's expression this service publishes
        // exactly as the model declares it — two values outside it, on two operations.
        ClauseRow {
            case: "a certificate authority id carrying spaces, on the signer delete".to_string(),
            action: "DeleteWorkloadIdentityProviderOutboundSigner",
            params: outbound_signer(A_WELL_FORMED_ACCOUNT_ID, "ca id with spaces"),
            expected: without_the_value(
                "outboundSigner.x509.certificateAuthorityId",
                &pattern_requirement(CERTIFICATE_AUTHORITY_ID_AS_PUBLISHED),
            ),
            unechoed: Some("ca id with spaces".to_string()),
        },
        ClauseRow {
            case: "a certificate authority id carrying a slash, on the signer create"
                .to_string(),
            action: "CreateWorkloadIdentityProviderOutboundSigner",
            params: outbound_signer(A_WELL_FORMED_ACCOUNT_ID, "ca/authority"),
            expected: without_the_value(
                "outboundSigner.x509.certificateAuthorityId",
                &pattern_requirement(CERTIFICATE_AUTHORITY_ID_AS_PUBLISHED),
            ),
            unechoed: Some("ca/authority".to_string()),
        },
        // The OTHER constraint class at the same position: a bound, whose clause states no
        // value either.
        ClauseRow {
            case: "a certificate authority id one past its published length".to_string(),
            action: "DeleteWorkloadIdentityProviderOutboundSigner",
            params: outbound_signer(A_WELL_FORMED_ACCOUNT_ID, &over_long_authority),
            expected: without_the_value(
                "outboundSigner.x509.certificateAuthorityId",
                &length_requirement(MAX_CERTIFICATE_AUTHORITY_ID),
            ),
            unechoed: Some(over_long_authority.clone()),
        },
        // A member of an input ITSELF, for two shapes the issue's own members do not target:
        // the same renderings answer there, so the opt-out above is about the expression and
        // not about the position.
        ClauseRow {
            case: "a provider name outside its published expression".to_string(),
            action: "CreateWorkloadIdentityProvider",
            params: vec![
                param("ProviderName", "a provider name"),
                param("Scheme", "SPIFFE"),
            ],
            expected: without_the_value(
                "providerName",
                &pattern_requirement(PROVIDER_NAME_AS_PUBLISHED),
            ),
            unechoed: Some("a provider name".to_string()),
        },
        // A value reached INSIDE a collection: the framework's own clause, with the value and
        // the model's expression as written.
        ClauseRow {
            case: "a tag key outside its alphabet, inside a list of structures".to_string(),
            action: "TagRole",
            params: vec![
                param("RoleName", "a-role"),
                param("Tags.member.1.Key", "team~alpha"),
                param("Tags.member.1.Value", "a-value"),
            ],
            expected: with_the_value(
                "team~alpha",
                "tags.1.member.key",
                &pattern_requirement(TAG_KEY_AS_MODELLED),
            ),
            unechoed: None,
        },
    ];
    // The account id again at a member of an input ITSELF — the same shape as the one reached
    // through the union above, so the two positions state the same published expression.
    rows.push(ClauseRow {
        case: "an owner account id outside its published expression".to_string(),
        action: "CreateDelegationRequest",
        params: vec![
            param("OwnerAccountId", "12345"),
            param("Description", "a delegation"),
            param("Permissions.PolicyTemplateArn", "arn:aws:iam::aws:policy/ReadOnlyAccess"),
            param("RequestorWorkflowId", "workflow-1"),
            param("NotificationChannel", "a.channel"),
            param("SessionDuration", "3600"),
        ],
        expected: without_the_value(
            "ownerAccountId",
            &pattern_requirement(ACCOUNT_ID_AS_PUBLISHED),
        ),
        unechoed: Some("12345".to_string()),
    });
    rows
}

/// RULE 1 + 2: the value half of a clause goes by the position the value was reached at, and
/// the `@pattern` requirement quotes the expression this service publishes for the member's
/// shape.
#[tokio::test]
async fn a_clause_states_the_value_only_where_its_position_says_so() {
    let router = router();
    for row in rows() {
        assert_refused(&router, row).await;
    }
}

/// One `PolicyExclusionList.member.<position>.*` entry naming a managed policy by ARN, and how
/// that element is printed in a clause quoting the list.
fn excluded_policy_arn(position: usize) -> (Vec<(String, String)>, String) {
    let arn = format!(
        "arn:aws:iam::{}:policy/excluded-{position:03}",
        account_id()
    );
    (
        vec![param(
            &format!("PolicyExclusionList.member.{position}.PolicyArn"),
            &arn,
        )],
        format!("PolicyIdentifier(policyArn={arn})"),
    )
}

/// One entry naming an inline policy by the entity it is attached to, and how that element is
/// printed: the union's member carrying the structure, printed under the shape its own members
/// declare.
fn excluded_inline_policy(position: usize) -> (Vec<(String, String)>, String) {
    let prefix = format!("PolicyExclusionList.member.{position}.InlinePolicyIdentifier");
    (
        vec![
            param(&format!("{prefix}.PolicyName"), "object-reader"),
            param(&format!("{prefix}.AttachmentType"), "user"),
            param(&format!("{prefix}.AttachmentName"), "a-reader"),
        ],
        "PolicyIdentifier(inlinePolicyIdentifier=InlinePolicyIdentifierType(policyName=\
         object-reader, attachmentType=user, attachmentName=a-reader))"
            .to_string(),
    )
}

/// One entry naming every policy of a type, and how that element is printed.
fn excluded_policy_type(position: usize) -> (Vec<(String, String)>, String) {
    (
        vec![param(
            &format!("PolicyExclusionList.member.{position}.PolicyType"),
            "aws-managed",
        )],
        "PolicyIdentifier(policyType=aws-managed)".to_string(),
    )
}

/// The parameters of a `SimulatePrincipalPolicy` call carrying an exclusion list of `count`
/// entries, and the rendering a clause quoting that list must state.
///
/// The entries span the three forms the union admits, so the rendering is pinned for each of
/// them and at more than one position.
fn exclusion_list(count: usize) -> (Vec<(String, String)>, String) {
    let mut params = vec![
        param(
            "PolicySourceArn",
            &format!("arn:aws:iam::{}:role/a-role-not-held", account_id()),
        ),
        param("ActionNames.member.1", "s3:GetObject"),
    ];
    let mut rendered = Vec::new();
    for position in 1..=count {
        let (entry, printed) = match position {
            1 => excluded_inline_policy(position),
            2 => excluded_policy_type(position),
            _ => excluded_policy_arn(position),
        };
        params.extend(entry);
        rendered.push(printed);
    }
    (params, format!("[{}]", rendered.join(", ")))
}

/// RULE 1, the quoting member: a clause about the member a simulation names the policies to
/// leave out by states the whole collection the request carried, element by element, rather
/// than the size summary the framework's own walk has for it.
#[tokio::test]
async fn an_exclusion_list_past_its_bound_is_quoted_element_by_element() {
    let router = router();
    let (params, rendered) = exclusion_list(MAX_EXCLUSIONS + 1);
    let (status, body) = call(&router, "SimulatePrincipalPolicy", &borrowed(&params)).await;
    assert_eq!(
        status, 400,
        "an exclusion list past its published bound must be refused, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        VALUE_REFUSAL_CODE,
        "expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
        error_code(&body)
    );
    let message = element(&body, "Message");
    assert_eq!(
        message,
        with_the_value(
            &rendered,
            "policyExclusionList",
            &length_requirement(MAX_EXCLUSIONS)
        ),
        "expected the clause to quote the submitted list element by element, got {message:?}"
    );
}

/// RULE 1, the control: a list AT its published bound breaks no bound, so the request gets
/// PAST input validation and is answered by the lookup instead — the modelled not-found for a
/// principal the account does not hold — with no clause about that member anywhere in it. The
/// quoting above is the refusal of an over-long list and not a refusal of the member.
#[tokio::test]
async fn an_exclusion_list_at_its_bound_earns_no_clause() {
    let router = router();
    let (params, _) = exclusion_list(MAX_EXCLUSIONS);
    let (status, body) = call(&router, "SimulatePrincipalPolicy", &borrowed(&params)).await;
    assert_eq!(
        status, 404,
        "a list at its published bound must reach the lookup, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "NoSuchEntity",
        "expected the modelled not-found for a principal the account does not hold, got {:?}: \
         {body}",
        error_code(&body)
    );
    assert!(
        !body.contains("policyExclusionList"),
        "a list at its published bound must earn no clause about the member, got {body}"
    );
}
