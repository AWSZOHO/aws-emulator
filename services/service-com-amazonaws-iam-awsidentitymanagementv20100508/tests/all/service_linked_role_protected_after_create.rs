// SPDX-License-Identifier: CC0-1.0

//! That a service-linked role the account asks for is MINTED and then PROTECTED, end to end
//! over the awsQuery wire.
//!
//! Two rules are under test, the second reachable only once the first holds:
//!
//! 1. **IAM mints a service-linked role for every AWS service principal that has registered
//!    one, under the name that service publishes for it** — `AWSServiceName` is "the service
//!    principal for the Amazon Web Services service to which this role is attached … To find
//!    the exact service principal for your service-linked role, see Amazon Web Services
//!    services that work with IAM … Look for the services that have Yes in the
//!    Service-Linked Role column" (`smithy_query(query="doc",
//!    shape="CreateServiceLinkedRoleRequest", member="AWSServiceName")`) — so the create is
//!    SERVED, 200 with the `Role`, filed under the path IAM reserves for such a role.
//! 2. **A role that exists because a service links it is modifiable only by that service**:
//!    "only the service that depends on the service-linked role can modify or delete the
//!    role on your behalf" (`UnmodifiableEntityException`), so a caller's attempt to change
//!    its permissions — embedding an inline policy, removing its permissions boundary — is
//!    refused HTTP 400 `UnmodifiableEntity` in the one sentence this service words that
//!    protection with, and writes nothing. The same calls on a role the ACCOUNT created are
//!    served, which is what makes the refusal about the role rather than about the
//!    operation.
//!
//! `tests/all/service_linked_role_registry.rs` is the suite for which values are served
//! versus refused, and `tests/all/protected_role_refusals.rs` the suite for the breadth of
//! the protection. This one pins the two rules TOGETHER for the service principals a client
//! establishes a role for before using the service at all: a principal the registry fails to
//! carry is refused where AWS mints, and then nothing of the protection behind it can be
//! reached.
//!
//! Each test is a TABLE whose rows differ along what the rules generalise over: the shape of
//! the principal's service label (one word, one word carrying an API generation's digit, a
//! hyphenated word, a label that is two words with no separator), the shape of the published
//! name (the service's own name in mixed case, an `Amazon`- or `AWS`-prefixed one, a name
//! naming the engine behind the service), the ASCII case the request spells the principal
//! in, whether a `CustomSuffix` comes with it, and which protected call was refused.
//!
//! The awsQuery harness (router, call, element) is the one `tests/all/user_lifecycle.rs`
//! owns, so every suite in this crate builds and reads a request the same way.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::PUBLISHED_SERVICE_LINKED_ROLE_NAMES;

use crate::protected_role_refusals::protected;
use crate::user_lifecycle::{account_id, call, element, elements, error_code, router};

/// The path IAM reserves for service-linked roles.
const SERVICE_LINKED_ROLE_PATH: &str = "/aws-service-role/";

/// A permission policy document, for the call that tries to embed one.
const PERMISSION_POLICY: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// A trust policy with a single statement, for the ordinary role the served leg uses.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// An AWS-managed policy's ARN — the form `PutRolePermissionsBoundary` takes without this
/// account having to hold the policy.
const MANAGED_POLICY_ARN: &str = "arn:aws:iam::aws:policy/ReadOnlyAccess";

/// The name of the inline policy the protected call tries to embed.
const INLINE_POLICY_NAME: &str = "Embedded";

/// One row: a service principal a client establishes a role for, and the role name that
/// service's own documentation publishes for it.
struct Registered {
    case: &'static str,
    service_principal: &'static str,
    published_role_name: &'static str,
}

/// Service principals whose role a client establishes before using the service, written out
/// here by hand so this suite pins the registry's CONTENT independently of the table the
/// service reads.
///
/// Source: the "Using service-linked roles for <service>" page of each service's own user
/// guide — the same documentation the service's own catalog cites — reached from AWS's
/// "Amazon Web Services services that work with IAM" table. Rows include services no report
/// named, so the rule is asserted past the principals any one report cited.
const REGISTERED: &[Registered] = &[
    Registered {
        case: "a one-word service label named for the service itself",
        service_principal: "lightsail.amazonaws.com",
        published_role_name: "AWSServiceRoleForLightsail",
    },
    Registered {
        case: "a service label that is two words with no separator",
        service_principal: "supportplans.amazonaws.com",
        published_role_name: "AWSServiceRoleForSupportPlans",
    },
    Registered {
        case: "a service label carrying its API generation's digit",
        service_principal: "inspector2.amazonaws.com",
        published_role_name: "AWSServiceRoleForAmazonInspector2",
    },
    Registered {
        case: "a published name carrying the engine behind the service",
        service_principal: "kafka.amazonaws.com",
        published_role_name: "AWSServiceRoleForKafka",
    },
    Registered {
        case: "a published name prefixed with the service's vendor",
        service_principal: "shield.amazonaws.com",
        published_role_name: "AWSServiceRoleForAWSShield",
    },
    Registered {
        case: "a long endpoint label whose name is the service's own",
        service_principal: "elasticfilesystem.amazonaws.com",
        published_role_name: "AWSServiceRoleForAmazonElasticFileSystem",
    },
    Registered {
        case: "a published name carrying the service's own capitalisation",
        service_principal: "memorydb.amazonaws.com",
        published_role_name: "AWSServiceRoleForMemoryDB",
    },
    Registered {
        case: "a one-word label whose name repeats it in mixed case",
        service_principal: "redshift.amazonaws.com",
        published_role_name: "AWSServiceRoleForRedshift",
    },
    Registered {
        case: "a one-word label whose name is the service's two words",
        service_principal: "apprunner.amazonaws.com",
        published_role_name: "AWSServiceRoleForAppRunner",
    },
];

/// One protected call: the action, and the parameters it carries beside `RoleName`, which
/// the suite adds in the spelling under test.
struct ProtectedCall {
    case: &'static str,
    action: &'static str,
    params: &'static [(&'static str, &'static str)],
}

/// The two changes to a service-linked role's PERMISSIONS this suite reads the protection
/// over: embedding an inline policy, and removing the role's permissions boundary.
const PROTECTED_CALLS: &[ProtectedCall] = &[
    ProtectedCall {
        case: "embedding an inline policy",
        action: "PutRolePolicy",
        params: &[
            ("PolicyName", INLINE_POLICY_NAME),
            ("PolicyDocument", PERMISSION_POLICY),
        ],
    },
    ProtectedCall {
        case: "removing the permissions boundary",
        action: "DeleteRolePermissionsBoundary",
        params: &[],
    },
];

/// The role names the account reports under the reserved path of `service_principal`.
async fn roles_linked_to(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    service_principal: &str,
) -> Vec<String> {
    let prefix = format!("{SERVICE_LINKED_ROLE_PATH}{service_principal}/");
    let (status, listed) = call(router, "ListRoles", &[("PathPrefix", prefix.as_str())]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the listing must be served, got {status}: {listed}"
    );
    elements(&listed, "RoleName")
}

/// RULE: a service principal that has registered a service-linked role is served — the
/// create answers 200 with the name that service publishes, filed under the reserved path of
/// that principal — and the stored record is what a read of that name answers with.
#[tokio::test]
async fn every_principal_that_registered_a_role_is_served_and_reads_back() {
    for row in REGISTERED {
        let case = row.case;
        // The row is the registry's own row: a row this suite writes out that the service
        // does not carry is a registry gap, which is what this asserts first.
        assert!(
            PUBLISHED_SERVICE_LINKED_ROLE_NAMES
                .iter()
                .any(|(principal, name)| {
                    *principal == row.service_principal && *name == row.published_role_name
                }),
            "case {case:?}: expected the registry to publish {:?} for {:?}",
            row.published_role_name,
            row.service_principal
        );

        // One account per row: the rows are independent services.
        let router = router();
        let (status, created) = call(
            &router,
            "CreateServiceLinkedRole",
            &[("AWSServiceName", row.service_principal)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create for {:?} to be served, got {status}: {created}",
            row.service_principal
        );
        assert_eq!(
            element(&created, "RoleName"),
            row.published_role_name,
            "case {case:?}: expected the published role name {:?}, got {:?}",
            row.published_role_name,
            element(&created, "RoleName")
        );
        let expected_path = format!("{SERVICE_LINKED_ROLE_PATH}{}/", row.service_principal);
        assert_eq!(
            element(&created, "Path"),
            expected_path,
            "case {case:?}: expected the reserved path {expected_path:?}, got {:?}",
            element(&created, "Path")
        );
        let expected_arn = format!(
            "arn:aws:iam::{}:role{expected_path}{}",
            account_id(),
            row.published_role_name
        );
        assert_eq!(
            element(&created, "Arn"),
            expected_arn,
            "case {case:?}: expected the ARN {expected_arn:?}, got {:?}",
            element(&created, "Arn")
        );

        // The round trip: the created record is the one a read of the published name
        // answers with, which is the name every client of that service asks for.
        let (status, fetched) = call(&router, "GetRole", &[("RoleName", row.published_role_name)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetRole on {:?} to be served, got {status}: {fetched}",
            row.published_role_name
        );
        assert_eq!(
            element(&fetched, "RoleId"),
            element(&created, "RoleId"),
            "case {case:?}: expected the created role to be the one read back, got {:?}",
            element(&fetched, "RoleId")
        );

        let listed = roles_linked_to(&router, case, row.service_principal).await;
        assert_eq!(
            listed,
            vec![row.published_role_name.to_string()],
            "case {case:?}: expected exactly the created role under {expected_path:?}, \
             got {listed:?}"
        );
    }
}

/// RULE: a service principal is a DNS-style name, so the ASCII case the request spells it in
/// addresses the same service and resolves the same published role, and a `CustomSuffix` is
/// joined to that published name rather than replacing it.
#[tokio::test]
async fn a_registered_principal_resolves_whatever_case_and_suffix_the_request_carries() {
    // Rows: an upper-cased spelling, a mixed-case spelling, and a `CustomSuffix` beside the
    // principal of the service whose role AWS publishes a suffixed form of ("some services do
    // not support the CustomSuffix parameter", `CreateServiceLinkedRole$CustomSuffix`).
    let rows: &[(&str, &str, &str, Option<&str>)] = &[
        (
            "an upper-cased principal",
            "LIGHTSAIL.AMAZONAWS.COM",
            "AWSServiceRoleForLightsail",
            None,
        ),
        (
            "a mixed-case principal",
            "SupportPlans.amazonaws.com",
            "AWSServiceRoleForSupportPlans",
            None,
        ),
        (
            "a custom suffix joined to the published name",
            "autoscaling.amazonaws.com",
            "AWSServiceRoleForAutoScaling_two",
            Some("two"),
        ),
    ];

    for (case, service_principal, expected_role_name, custom_suffix) in rows {
        let router = router();
        let mut params = vec![("AWSServiceName", *service_principal)];
        if let Some(suffix) = custom_suffix {
            params.push(("CustomSuffix", suffix));
        }

        let (status, created) = call(&router, "CreateServiceLinkedRole", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status}: {created}"
        );
        assert_eq!(
            element(&created, "RoleName"),
            *expected_role_name,
            "case {case:?}: expected the role name {expected_role_name:?}, got {:?}",
            element(&created, "RoleName")
        );
        let (status, fetched) = call(&router, "GetRole", &[("RoleName", expected_role_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetRole on {expected_role_name:?} to be served, \
             got {status}: {fetched}"
        );
        assert_eq!(
            element(&fetched, "RoleId"),
            element(&created, "RoleId"),
            "case {case:?}: expected the created role to be the one read back, got {:?}",
            element(&fetched, "RoleId")
        );
    }
}

/// RULE: the role a service links is modifiable only by that service, so a caller's change
/// to its permissions is refused 400 `UnmodifiableEntity` with the one sentence this service
/// words that protection with — the role name quoted as the request spelled it — and nothing
/// is written: no inline policy is left behind, and the role is still the one the create
/// minted.
#[tokio::test]
async fn a_created_service_linked_role_is_protected_from_permission_changes() {
    for row in REGISTERED {
        let case = row.case;
        let router = router();

        let (status, created) = call(
            &router,
            "CreateServiceLinkedRole",
            &[("AWSServiceName", row.service_principal)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status}: {created}"
        );
        let minted = element(&created, "RoleName");

        // Rows spanning the protected call and the spelling the request names the role by:
        // the refusal quotes what the REQUEST carried, not what the store holds.
        let spellings = [
            ("as minted", minted.clone()),
            ("upper-cased", minted.to_uppercase()),
        ];
        for (spelling_case, spelling) in &spellings {
            for ProtectedCall {
                case: refused_case,
                action,
                params,
            } in PROTECTED_CALLS
            {
                let case = format!("{case} / {spelling_case} / {refused_case}");
                let mut all = vec![("RoleName", spelling.as_str())];
                all.extend_from_slice(params);
                let (status, body) = call(&router, action, &all).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a protected change must be refused, got {status}: {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "UnmodifiableEntity",
                    "case {case:?}: expected the modelled awsQuery code, got {:?}",
                    error_code(&body)
                );
                let message = element(&body, "Message");
                assert_eq!(
                    message,
                    protected(spelling),
                    "case {case:?}: expected the service's one protected-role sentence, \
                     got {message:?}"
                );
            }
        }

        // Nothing the refused calls asked for happened: no inline policy was embedded, and
        // the role is still the record the create minted.
        let (status, listed) = call(&router, "ListRolePolicies", &[("RoleName", &minted)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListRolePolicies must be served, got {status}: {listed}"
        );
        assert!(
            elements(&listed, "member").is_empty(),
            "case {case:?}: a refused put must leave no inline policy: {listed}"
        );
        let (status, body) = call(
            &router,
            "GetRolePolicy",
            &[("RoleName", &minted), ("PolicyName", INLINE_POLICY_NAME)],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused put must leave nothing to read, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity for the unwritten policy, got {:?}",
            error_code(&body)
        );
        let (status, fetched) = call(&router, "GetRole", &[("RoleName", &minted)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the refused calls must have left the role, got {status}: {fetched}"
        );
        assert_eq!(
            element(&fetched, "RoleId"),
            element(&created, "RoleId"),
            "case {case:?}: expected the minted role untouched, got {:?}",
            element(&fetched, "RoleId")
        );
    }
}

/// RULE: the protection is about the ROLE, not about the operations — so both calls refused
/// above are served on a role the account created for itself, with the same arguments.
#[tokio::test]
async fn the_same_calls_are_served_on_a_role_the_account_created() {
    let router = router();
    let role_name = "OrdinaryRole";

    let (status, body) = call(
        &router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture CreateRole must succeed, got {status}: {body}"
    );

    let (status, body) = call(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", role_name),
            ("PolicyName", INLINE_POLICY_NAME),
            ("PolicyDocument", PERMISSION_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"embedding an inline policy\": expected the call to be served on an ordinary \
         role, got {status}: {body}"
    );

    // The boundary has to be there for its removal to be the call under test.
    let (status, body) = call(
        &router,
        "PutRolePermissionsBoundary",
        &[
            ("RoleName", role_name),
            ("PermissionsBoundary", MANAGED_POLICY_ARN),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture PutRolePermissionsBoundary must succeed, got {status}: {body}"
    );
    let (status, body) = call(
        &router,
        "DeleteRolePermissionsBoundary",
        &[("RoleName", role_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"removing the permissions boundary\": expected the call to be served on an \
         ordinary role, got {status}: {body}"
    );

    // And what the served calls wrote is what a read reports: the inline policy is there and
    // the boundary is gone.
    let (status, listed) = call(&router, "ListRolePolicies", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "ListRolePolicies must be served, got {status}: {listed}"
    );
    assert_eq!(
        elements(&listed, "member"),
        vec![INLINE_POLICY_NAME.to_string()],
        "expected the embedded policy to be reported, got {listed}"
    );
    let (status, fetched) = call(&router, "GetRole", &[("RoleName", role_name)]).await;
    assert_eq!(status, 200, "GetRole must be served, got {status}: {fetched}");
    assert!(
        elements(&fetched, "PermissionsBoundaryArn").is_empty(),
        "expected the removed boundary to be gone, got {fetched}"
    );
}
