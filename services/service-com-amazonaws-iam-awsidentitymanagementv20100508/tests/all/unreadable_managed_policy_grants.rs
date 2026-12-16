// SPDX-License-Identifier: CC0-1.0

//! What the operations that read an IDENTITY's attached policies answer when one of those
//! attachments is a published policy this emulator holds no text for, end to end over the
//! awsQuery wire.
//!
//! The RULE under test: **every one of those operations answers only the errors its model
//! declares, so a grant whose document is not held degrades the report rather than refusing
//! the call — each report is computed from the documents that ARE held, and a simulated
//! decision reads the unreadable grant exactly as this service's own request-time authorizer
//! reads one: it grounds no deny and overturns none, so a request the held documents neither
//! grant nor explicitly deny is reported `allowed`, which is the answer the principal's own
//! call gets.** The catalog of policies AWS publishes is a SUBSET of AWS's, so an attachment
//! it holds no text for is a state any account of this emulator can reach by attaching a
//! published ARN; none of these operations models "a document this request needed is not
//! available", and a client branching on a refusal code cannot act on one its service never
//! returns.
//!
//! The rows span what the rule generalises over: WHICH published policy the attachment names
//! (read off the catalog itself, so entries no fixture cites are covered, and an entry added
//! later is too), what the documents that ARE held say about the simulated request (nothing,
//! an `Allow`, an explicit `Deny`), whether the pair is one the action could have been made
//! as at all, and WHICH operation reads the attachment — the simulation, the context-key
//! report, the policies-granting-access list, and the two access-advisor reports.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns; the simulation request
//! builder and the decision reader are the ones `tests/all/policy_simulation.rs` owns, the
//! pair `tests/all/published_cloudformation_read_only_grants.rs` reads a HELD document's
//! grants through.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::policy_simulation::{reported, simulate, ALLOWED, EXPLICIT_DENY, IMPLICIT_DENY};
use crate::user_lifecycle::{account_id, await_completed_report, call, element, elements, router};

/// A trust policy with a single statement, which every role here needs to exist at all.
const TRUST_POLICY: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Principal":{"Service":"cloudformation.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
);

/// The inline document a role carries BESIDE an unreadable grant, so every row can be asked
/// what a held `Allow`, a held explicit `Deny` and a held document's silence each decide.
///
/// Its condition names one context key, which is what the context-key report must find in it —
/// and the only key it may find, since the unreadable grant beside it references none here.
const HELD_DOCUMENT: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":["#,
    r#"{"Effect":"Allow","Action":"logs:CreateLogGroup","Resource":"*","#,
    r#""Condition":{"StringEquals":{"aws:PrincipalTag/team":"orders"}}},"#,
    r#"{"Effect":"Deny","Action":"s3:DeleteBucket","Resource":"*"}]}"#
);

/// The name the inline document above is embedded under.
const HELD_POLICY_NAME: &str = "held-inline-grant";

/// The context key [`HELD_DOCUMENT`] tests, and the only one these principals reference.
const HELD_CONTEXT_KEY: &str = "aws:PrincipalTag/team";

/// How many published entries whose text is unheld the tables span.
///
/// More than one, so the rule is asserted of entries the issue that filed this behaviour did
/// not cite; bounded, so the suite stays fast.
const UNHELD_ENTRIES: usize = 4;

/// The published policies this emulator holds no text for and an identity of this account may
/// take — the attachments that resolve to no document.
///
/// Read off the catalog itself (`state::AWS_MANAGED_POLICIES`) rather than written out here,
/// so the table is about the CLASS and not about one policy's name. The policies AWS files
/// under the path it reserves for service-linked roles are left out: no identity of an account
/// may take one, so they cannot be attached to the roles these rows build.
fn unheld_published_policies() -> Vec<&'static state::AwsManagedPolicy> {
    state::AWS_MANAGED_POLICIES
        .iter()
        .filter(|entry| {
            entry.document.is_none()
                && entry.is_attachable
                && !entry.is_reserved_for_service_linked_role()
        })
        .take(UNHELD_ENTRIES)
        .collect()
}

/// Create the role `role_name`, attach `policy_arn` to it and embed [`HELD_DOCUMENT`] in it
/// when `held` asks for it, answering the ARN IAM minted for the role.
///
/// The ARN is read off the response rather than constructed, so every call below addresses the
/// principal IAM actually holds.
async fn role_carrying(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    policy_arn: &str,
    held: bool,
) -> String {
    let (status, body) = call(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole must succeed, got {status}: {body}"
    );
    let role_arn = element(&body, "Arn");
    let (status, attached) = call(
        router,
        "AttachRolePolicy",
        &[("RoleName", role_name), ("PolicyArn", policy_arn)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AttachRolePolicy {policy_arn} must succeed, got {status}: {attached}"
    );
    if held {
        let (status, put) = call(
            router,
            "PutRolePolicy",
            &[
                ("RoleName", role_name),
                ("PolicyName", HELD_POLICY_NAME),
                ("PolicyDocument", HELD_DOCUMENT),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePolicy must succeed, got {status}: {put}"
        );
    }
    role_arn
}

/// One simulated pair: what it is about, the action and resource asked about, whether the role
/// also carries [`HELD_DOCUMENT`], and the decision the rule requires.
struct Pair {
    name: &'static str,
    action: &'static str,
    /// The resource the request names, or `None` for a request that names none — which asks
    /// what the documents decide about "* (all resources)".
    resource: Option<String>,
    held: bool,
    expected: &'static str,
}

/// The simulation table, spanning what the HELD documents say about the pair and whether the
/// pair is one the action could have been made as.
fn pairs() -> Vec<Pair> {
    let log_group = format!("arn:aws:logs:us-west-2:{}:log-group:orders", account_id());
    vec![
        Pair {
            name: "an action no held document states, with the unreadable grant alone",
            action: "cloudformation:DescribeStacks",
            resource: None,
            held: false,
            expected: ALLOWED,
        },
        Pair {
            name: "a write no held document states either",
            action: "cloudformation:CreateStack",
            resource: None,
            held: false,
            expected: ALLOWED,
        },
        Pair {
            name: "an action a held document allows, its condition value supplied",
            action: "logs:CreateLogGroup",
            resource: Some(log_group),
            held: true,
            expected: ALLOWED,
        },
        Pair {
            name: "an action a held document explicitly denies",
            action: "s3:DeleteBucket",
            resource: Some("arn:aws:s3:::orders-assets".to_string()),
            held: true,
            expected: EXPLICIT_DENY,
        },
        Pair {
            name: "an action no held document states, beside documents that are held",
            action: "ec2:DescribeInstances",
            resource: None,
            held: true,
            expected: ALLOWED,
        },
        Pair {
            name: "a pair naming a resource of another service than the action acts on",
            action: "cloudformation:DescribeStacks",
            resource: Some("arn:aws:s3:::orders-assets".to_string()),
            held: false,
            expected: IMPLICIT_DENY,
        },
    ]
}

/// The context entry that supplies the value [`HELD_DOCUMENT`]'s condition tests, so the pair
/// it guards is decided rather than left short of a value.
fn supplied_team_tag() -> Vec<(String, String)> {
    vec![
        (
            "ContextEntries.member.1.ContextKeyName".to_string(),
            HELD_CONTEXT_KEY.to_string(),
        ),
        (
            "ContextEntries.member.1.ContextKeyValues.member.1".to_string(),
            "orders".to_string(),
        ),
        (
            "ContextEntries.member.1.ContextKeyType".to_string(),
            "string".to_string(),
        ),
    ]
}

/// RULE: `SimulatePrincipalPolicy` of a principal carrying a published grant whose text this
/// emulator does not hold answers the simulation — never a refusal outside the operation's
/// modelled errors — and decides each pair from the documents that ARE held, reading the
/// unreadable grant the way the authorizer does: the held explicit deny stands, the held allow
/// stands, a pair the action could not have been made as is nothing permitted, and a request
/// the held documents say nothing about is allowed.
#[tokio::test]
async fn a_grant_whose_text_is_unheld_is_simulated_rather_than_refused() {
    let router = router();
    let unheld = unheld_published_policies();
    assert!(
        unheld.len() >= 2,
        "the catalog must publish at least two attachable policies whose text is unheld for \
         this rule to be about a class rather than one entry, got {}",
        unheld.len()
    );
    let context = supplied_team_tag();
    for (index, entry) in unheld.iter().enumerate() {
        let policy_arn = entry.arn();
        let setup = format!("a role carrying {policy_arn}");
        // Two principals per entry: one whose ONLY grant is the attachment whose text is not
        // held, and one that also embeds a document that IS held, so the rows can ask what
        // each kind of held statement decides beside the same unreadable grant.
        let grant_alone = role_carrying(
            &router,
            &setup,
            &format!("unheld-grant-{index}"),
            &policy_arn,
            false,
        )
        .await;
        let beside_held = role_carrying(
            &router,
            &setup,
            &format!("unheld-beside-held-{index}"),
            &policy_arn,
            true,
        )
        .await;
        for pair in pairs() {
            let case = format!("{} carrying {policy_arn}", pair.name);
            let role_arn = if pair.held { &beside_held } else { &grant_alone };
            let named: Vec<&str> = pair.resource.as_deref().into_iter().collect();
            let (status, body) =
                simulate(&router, role_arn, &[pair.action], &named, &context).await;
            assert_eq!(
                status, 200,
                "case {case:?}: SimulatePrincipalPolicy must answer the simulation, got \
                 {status}: {body}"
            );
            assert_eq!(
                reported(&body),
                vec![(pair.action.to_string(), pair.expected.to_string())],
                "case {case:?}: expected {} for {} on {:?}, got {body}",
                pair.expected,
                pair.action,
                pair.resource
            );
        }
    }
}

/// RULE: the reports that read an identity's attached policies — the context keys they
/// reference, the policies granting access to a service, and the two access-advisor reports —
/// answer from the documents that ARE held when one attachment's text is not, rather than
/// refusing the whole report: a grant whose text is not held names no context key, grants
/// access to no service and puts no service in reach.
#[tokio::test]
async fn the_reports_of_an_identitys_policies_answer_from_the_documents_that_are_held() {
    let router = router();
    let unheld = unheld_published_policies();
    assert!(
        unheld.len() >= 2,
        "the catalog must publish at least two attachable policies whose text is unheld, got {}",
        unheld.len()
    );
    for (index, entry) in unheld.iter().enumerate() {
        let policy_arn = entry.arn();
        let case = format!("reports for a role carrying {policy_arn}");
        let role_name = format!("unheld-reports-{index}");
        let role_arn = role_carrying(&router, &case, &role_name, &policy_arn, true).await;

        // The keys the principal's policies reference: the one the HELD document tests, and
        // nothing from the grant whose text is not held.
        let (status, body) = call(
            &router,
            "GetContextKeysForPrincipalPolicy",
            &[("PolicySourceArn", &role_arn)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetContextKeysForPrincipalPolicy must answer the report, got \
             {status}: {body}"
        );
        assert_eq!(
            elements(&body, "member"),
            vec![HELD_CONTEXT_KEY.to_string()],
            "case {case:?}: expected the key the held document tests and no other, got {body}"
        );

        // Which policies grant access to a namespace: the held document for the one it allows
        // an action of, and nothing for the namespace it only denies.
        for (namespace, expected) in [
            ("logs", vec![HELD_POLICY_NAME.to_string()]),
            ("s3", Vec::new()),
        ] {
            let (status, body) = call(
                &router,
                "ListPoliciesGrantingServiceAccess",
                &[
                    ("Arn", &role_arn),
                    ("ServiceNamespaces.member.1", namespace),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListPoliciesGrantingServiceAccess must answer the list for \
                 {namespace:?}, got {status}: {body}"
            );
            assert_eq!(
                elements(&body, "PolicyName"),
                expected,
                "case {case:?}: expected {expected:?} for {namespace:?}, got {body}"
            );
        }

        // What the resource could access using its permissions policies: the service the held
        // document allows an action of, and no service from the grant whose text is not held.
        let (status, body) = call(
            &router,
            "GenerateServiceLastAccessedDetails",
            &[("Arn", &role_arn)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GenerateServiceLastAccessedDetails must succeed, got {status}: {body}"
        );
        let job_id = element(&body, "JobId");
        await_completed_report(&router, &case, &job_id).await;
        let (status, body) = call(
            &router,
            "GetServiceLastAccessedDetails",
            &[("JobId", &job_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetServiceLastAccessedDetails must answer the report, got {status}: \
             {body}"
        );
        assert_eq!(
            elements(&body, "ServiceNamespace"),
            vec!["logs".to_string()],
            "case {case:?}: expected the one service the held document reaches, got {body}"
        );
        let (status, body) = call(
            &router,
            "GetServiceLastAccessedDetailsWithEntities",
            &[("JobId", &job_id), ("ServiceNamespace", "logs")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetServiceLastAccessedDetailsWithEntities must answer the report, \
             got {status}: {body}"
        );
        assert_eq!(
            elements(&body, "Name"),
            vec![role_name.clone()],
            "case {case:?}: expected the role the held document puts in reach of the service, \
             got {body}"
        );
    }
}
