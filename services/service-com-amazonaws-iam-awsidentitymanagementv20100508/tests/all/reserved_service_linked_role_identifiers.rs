// SPDX-License-Identifier: CC0-1.0

//! The role PATH and role NAME forms AWS reserves for its own service-linked roles, end to end
//! over the awsQuery wire.
//!
//! RULE under test: a service-linked role is minted by `CreateServiceLinkedRole` alone, and two
//! identifier forms say a role is one of those — the path such a role is filed under
//! (`/aws-service-role`) and the prefix its name carries (`AWSServiceRoleFor`). Both are
//! RESERVED, so an ordinary `CreateRole` asking for either is refused with the modelled
//! `InvalidInputException` (HTTP 400, awsQuery code `InvalidInput`) carrying the fixed sentence
//! for that identifier, and no role is created. Every other path and name is minted as before,
//! which is what keeps the refusal about the reservation and not about creating roles.
//!
//! No single recorded request is the specification, so each suite is a TABLE whose rows differ
//! along what the rule generalises over: WHICH identifier is reserved, the casing it is spelled
//! in (IAM identifiers "are not distinguished by case"), how much follows the reserved prefix,
//! and the near misses one character either side of each prefix — plus the ordinary path and
//! name that must still be served.
//!
//! The awsQuery harness (router, call, element, error_code) is the one `tests/all/user_lifecycle.rs`
//! owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{call, element, error_code, router};

/// The trust policy every role this suite asks for carries, which nothing here is about.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The two sentences, written out here rather than read off the implementation's constants,
/// because what this suite pins is the text on the WIRE. Both are entirely fixed: nothing in
/// either comes from the request.
const RESERVED_PATH: &str =
    "Paths beginning with '/aws-service-role' are reserved for AWS Service Linked Roles";
const RESERVED_NAME: &str =
    "Role name prefix AWSServiceRoleFor can only be used for AWS Service Linked Roles";

/// One `CreateRole` call, carrying `Path` only where the row supplies one.
async fn create_role(
    router: &MultiServiceRouter,
    role_name: &str,
    path: Option<&str>,
) -> (u16, String) {
    let mut params: Vec<(&str, &str)> = vec![
        ("RoleName", role_name),
        ("AssumeRolePolicyDocument", TRUST_POLICY),
    ];
    if let Some(path) = path {
        params.push(("Path", path));
    }
    call(router, "CreateRole", &params).await
}

/// Whether `GetRole` resolves a role under `role_name`.
async fn role_is_held(router: &MultiServiceRouter, role_name: &str) -> bool {
    let (status, _) = call(router, "GetRole", &[("RoleName", role_name)]).await;
    status == 200
}

/// One row: the identifiers the create asks for, and the sentence IAM refuses it with — `None`
/// where the create must be served.
struct Row {
    case: &'static str,
    role_name: &'static str,
    path: Option<&'static str>,
    refused_with: Option<&'static str>,
}

/// The identifiers the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "an ordinary name at the default path, the positive control",
        role_name: "Deployer",
        path: None,
        refused_with: None,
    },
    Row {
        case: "an ordinary name under a path of the account's own",
        role_name: "TeamDeployer",
        path: Some("/team/tools/"),
        refused_with: None,
    },
    Row {
        case: "the reserved path with a service segment under it",
        role_name: "PathReserved",
        path: Some("/aws-service-role/sim2real/"),
        refused_with: Some(RESERVED_PATH),
    },
    Row {
        case: "the reserved path with nothing under it",
        role_name: "PathReservedBare",
        path: Some("/aws-service-role/"),
        refused_with: Some(RESERVED_PATH),
    },
    Row {
        case: "the reserved segment spelled in another casing",
        role_name: "PathReservedCased",
        path: Some("/AWS-Service-Role/ec2.amazonaws.com/"),
        refused_with: Some(RESERVED_PATH),
    },
    Row {
        case: "a path that merely begins in the reserved segment",
        role_name: "PathReservedLonger",
        path: Some("/aws-service-roles/"),
        refused_with: Some(RESERVED_PATH),
    },
    Row {
        case: "a path one character short of the reserved segment",
        role_name: "PathNearMiss",
        path: Some("/aws-service-rol/"),
        refused_with: None,
    },
    Row {
        case: "the reserved segment below the account root rather than at it",
        role_name: "PathBelowRoot",
        path: Some("/team/aws-service-role/"),
        refused_with: None,
    },
    Row {
        case: "the reserved name prefix with a service name behind it",
        role_name: "AWSServiceRoleForSim2real",
        path: None,
        refused_with: Some(RESERVED_NAME),
    },
    Row {
        case: "the reserved name prefix with nothing behind it",
        role_name: "AWSServiceRoleFor",
        path: None,
        refused_with: Some(RESERVED_NAME),
    },
    Row {
        case: "the reserved name prefix in another casing",
        role_name: "awsserviceroleforsim2real",
        path: None,
        refused_with: Some(RESERVED_NAME),
    },
    Row {
        case: "the reserved name prefix under a path of the account's own",
        role_name: "AWSServiceRoleForPathed",
        path: Some("/team/"),
        refused_with: Some(RESERVED_NAME),
    },
    Row {
        case: "a name one character short of the reserved prefix",
        role_name: "AWSServiceRoleFo",
        path: None,
        refused_with: None,
    },
    Row {
        case: "a name carrying the reserved prefix after its first characters",
        role_name: "MyAWSServiceRoleForThing",
        path: None,
        refused_with: None,
    },
    Row {
        case: "both identifiers reserved, which is refused for the path",
        role_name: "AWSServiceRoleForBoth",
        path: Some("/aws-service-role/sim2real/"),
        refused_with: Some(RESERVED_PATH),
    },
];

/// RULE: `CreateRole` refuses the reserved service-linked-role path and the reserved name
/// prefix — `InvalidInput`, HTTP 400, the fixed sentence for that identifier — and creates no
/// role, while every other path and name is created and reads back.
#[tokio::test]
async fn the_reserved_service_linked_role_identifiers_are_refused_and_create_nothing() {
    let router = router();
    for row in ROWS {
        let (status, body) = create_role(&router, row.role_name, row.path).await;
        let Some(expected) = row.refused_with else {
            assert_eq!(
                status, 200,
                "case {:?}: the create must be served, got {status}: {body}",
                row.case
            );
            assert!(
                role_is_held(&router, row.role_name).await,
                "case {:?}: a served create must leave the role readable",
                row.case
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got {status}: {body}",
            row.case
        );
        let code = error_code(&body);
        assert_eq!(
            code, "InvalidInput",
            "case {:?}: expected the modelled awsQuery code, got {code:?}: {body}",
            row.case
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, expected,
            "case {:?}: expected {expected:?}, got {message:?}",
            row.case
        );
        assert!(
            !role_is_held(&router, row.role_name).await,
            "case {:?}: a refused create must persist nothing",
            row.case
        );
    }
}

/// RULE: the reservation is about `CreateRole`, not about the identifiers themselves — the
/// service's OWN mint files a role at exactly that path and under exactly that name prefix, and
/// that role reads back, so the refusal above withholds no role AWS creates.
#[tokio::test]
async fn the_service_mint_still_files_a_role_at_the_reserved_identifiers() {
    let router = router();
    // The catalog is read rather than retyped, so this row is whatever the first published
    // service-linked role is rather than a name written out here.
    let (principal, published_name) =
        *service_com_amazonaws_iam_awsidentitymanagementv20100508::state::PUBLISHED_SERVICE_LINKED_ROLE_NAMES
            .first()
            .expect("the published service-linked role catalog carries at least one row");
    let (status, body) = call(
        &router,
        "CreateServiceLinkedRole",
        &[("AWSServiceName", principal)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {principal:?}: the service mint must be served, got {status}: {body}"
    );
    let path = element(&body, "Path");
    assert!(
        path.starts_with("/aws-service-role/"),
        "case {principal:?}: expected the reserved path, got {path:?}"
    );
    let role_name = element(&body, "RoleName");
    assert_eq!(
        role_name, published_name,
        "case {principal:?}: expected the published role name, got {role_name:?}"
    );
    assert!(
        role_is_held(&router, &role_name).await,
        "case {principal:?}: the minted role must be readable"
    );
}
