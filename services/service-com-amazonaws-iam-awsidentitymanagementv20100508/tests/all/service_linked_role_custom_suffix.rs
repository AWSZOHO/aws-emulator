// SPDX-License-Identifier: CC0-1.0

//! WHICH services accept a `CustomSuffix` on `CreateServiceLinkedRole`, end to end over the
//! awsQuery wire.
//!
//! RULE: the name of a service-linked role is the one the SERVICE provides, and a
//! `CustomSuffix` is "a string that you provide, which is combined with the service-provided
//! prefix to form the complete role name" only where that service supports it — "some
//! services do not support the CustomSuffix parameter. If you provide an optional suffix and
//! the operation fails, try the operation again without the suffix"
//! (`smithy_query(query="doc", shape="CreateServiceLinkedRoleRequest",
//! member="CustomSuffix")`). So a create that supplies a suffix for a service whose published
//! role takes none is refused with the operation's `InvalidInputException` (HTTP 400, awsQuery
//! code `InvalidInput`) and the sentence `Custom suffix is not allowed for <AWSServiceName>`,
//! nothing is filed under the suffixed name, and the same create WITHOUT the suffix is served;
//! while the service that does publish a suffixed form takes one, joined to the published name
//! with `_`.
//!
//! Why it matters: a role filed under a name its owning service does not recognise is a role
//! that service will never use, and a caller that is told `AccessDenied` instead learns
//! nothing about the suffix it supplied.
//!
//! The rows differ along what the rule generalises over: the number of labels the service
//! principal carries, the ASCII case the request spells it in, the shape of the suffix (a
//! word, a digit, a value carrying `_` of its own, a mixed-case one), and — for the served
//! half — the service that publishes a suffixed role.
//!
//! The awsQuery harness (router, call, element) is the one `tests/all/user_lifecycle.rs` owns.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::user_lifecycle::{call, element, error_code, router};

/// One row of the refused half: a registered service principal whose published role takes no
/// suffix, the suffix the create supplies, and the name AWS publishes for that service.
struct Refused {
    case: &'static str,
    service_principal: &'static str,
    custom_suffix: &'static str,
    published_role_name: &'static str,
}

/// Rows spanning the principal's label count and ASCII case and the shape of the suffix.
///
/// SOURCE for every published name: the catalog of the role AWS publishes per service
/// principal (`state::PUBLISHED_SERVICE_LINKED_ROLE_NAMES`), which each row is asserted to
/// agree with, so a row is a registered service rather than an unknown one.
const REFUSED: &[Refused] = &[
    Refused {
        case: "a two-label principal with a word suffix",
        service_principal: "elasticfilesystem.amazonaws.com",
        custom_suffix: "backups",
        published_role_name: "AWSServiceRoleForAmazonElasticFileSystem",
    },
    Refused {
        case: "a three-label feature principal with a digit suffix",
        service_principal: "replicator.lambda.amazonaws.com",
        custom_suffix: "1",
        published_role_name: "AWSServiceRoleForLambdaReplicator",
    },
    Refused {
        case: "a three-label feature principal with a suffix carrying a separator",
        service_principal: "vpcorigin.cloudfront.amazonaws.com",
        custom_suffix: "Edge_2",
        published_role_name: "AWSServiceRoleForCloudFrontVPCOrigin",
    },
    Refused {
        case: "an upper-cased spelling of the principal",
        service_principal: "ECS.AMAZONAWS.COM",
        custom_suffix: "probe",
        published_role_name: "AWSServiceRoleForECS",
    },
    Refused {
        case: "a four-label principal with a mixed-case suffix",
        service_principal: "dynamodb.application-autoscaling.amazonaws.com",
        custom_suffix: "MixedCase1",
        published_role_name: "AWSServiceRoleForApplicationAutoScaling_DynamoDBTable",
    },
];

/// The suffixes the served half supplies for the service that publishes a suffixed role: a
/// word, a digit, a value carrying `_` of its own, and a mixed-case one.
const ACCEPTED_SUFFIXES: &[&str] = &["debug", "7", "Fleet_7", "Audit"];

/// The sentence IAM refuses a suffix for a service whose role takes none with. Written out
/// here rather than read from the implementation, so a changed constant fails here rather than
/// agreeing with itself: its only variable part is the value the request supplied for
/// `AWSServiceName`.
fn not_allowed(service_principal: &str) -> String {
    format!("Custom suffix is not allowed for {service_principal}")
}

/// The form parameters a create is driven with.
fn create_params<'row>(
    service_principal: &'row str,
    custom_suffix: Option<&'row str>,
) -> Vec<(&'row str, &'row str)> {
    let mut params = vec![("AWSServiceName", service_principal)];
    if let Some(suffix) = custom_suffix {
        params.push(("CustomSuffix", suffix));
    }
    params
}

/// RULE, the refused half: a `CustomSuffix` supplied for a registered service whose published
/// role takes none is refused `InvalidInput` in AWS's sentence for that class, nothing is filed
/// under the suffixed name, and the same create without the suffix is served under the name
/// AWS publishes.
#[tokio::test]
async fn a_custom_suffix_is_refused_for_a_service_whose_role_takes_none() {
    for row in REFUSED {
        let case = row.case;
        // The row names a REGISTERED service: the refusal under test is about the suffix and
        // not about a principal no service publishes a role for.
        assert_eq!(
            state::published_service_linked_role_name(row.service_principal),
            Some(row.published_role_name),
            "case {case:?}: expected the registry to publish {:?} for {:?}, got {:?}",
            row.published_role_name,
            row.service_principal,
            state::published_service_linked_role_name(row.service_principal)
        );
        assert!(
            !state::service_linked_role_accepts_custom_suffix(row.service_principal),
            "case {case:?}: the row is about a service that publishes no suffixed role"
        );

        // One account per row: the rows are independent services.
        let router = router();
        let (status, body) = call(
            &router,
            "CreateServiceLinkedRole",
            &create_params(row.service_principal, Some(row.custom_suffix)),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the suffix to be refused with 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInput",
            "case {case:?}: expected InvalidInput, got {:?}: {body}",
            error_code(&body)
        );
        let expected = not_allowed(row.service_principal);
        assert_eq!(
            element(&body, "Message"),
            expected,
            "case {case:?}: expected the message {expected:?}, got {:?}",
            element(&body, "Message")
        );

        // Nothing was filed under the name the suffix would have built.
        let suffixed = format!("{}_{}", row.published_role_name, row.custom_suffix);
        let (status, read) = call(&router, "GetRole", &[("RoleName", suffixed.as_str())]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused create must file no role under {suffixed:?}, got \
             {status}: {read}"
        );

        // And the same create WITHOUT the suffix is served, under the published name: the
        // refusal is about the suffix alone, which is what its documentation tells the caller
        // ("try the operation again without the suffix").
        let (status, created) = call(
            &router,
            "CreateServiceLinkedRole",
            &create_params(row.service_principal, None),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the suffix-free create to be served, got {status}: {created}"
        );
        assert_eq!(
            element(&created, "RoleName"),
            row.published_role_name,
            "case {case:?}: expected the published role name {:?}, got {:?}",
            row.published_role_name,
            element(&created, "RoleName")
        );
    }
}

/// RULE, the served half: the service that publishes a suffixed form of its role takes a
/// `CustomSuffix` whatever shape it has, joined to the published name with `_`, and the role
/// that create mints is the one a later `GetRole` answers with.
#[tokio::test]
async fn the_service_that_publishes_a_suffixed_role_takes_one() {
    // SOURCE: the catalog's own list of the services whose role AWS publishes a suffixed form
    // of, so this suite drives the services the implementation serves rather than a list of
    // its own.
    assert!(
        !state::SERVICE_PRINCIPALS_TAKING_A_CUSTOM_SUFFIX.is_empty(),
        "the catalog must name at least one service whose role takes a suffix"
    );

    for service_principal in state::SERVICE_PRINCIPALS_TAKING_A_CUSTOM_SUFFIX {
        let published = state::published_service_linked_role_name(service_principal)
            .unwrap_or_else(|| panic!("case {service_principal:?}: the registry must publish it"));

        let router = router();
        for suffix in ACCEPTED_SUFFIXES {
            let case = format!("{service_principal} / {suffix}");
            let (status, created) = call(
                &router,
                "CreateServiceLinkedRole",
                &create_params(service_principal, Some(suffix)),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the suffixed create to be served, got {status}: {created}"
            );
            let expected_name = format!("{published}_{suffix}");
            assert_eq!(
                element(&created, "RoleName"),
                expected_name,
                "case {case:?}: expected the role name {expected_name:?}, got {:?}",
                element(&created, "RoleName")
            );

            // The round trip: the create's record is what a read of that name answers with.
            let (status, read) =
                call(&router, "GetRole", &[("RoleName", expected_name.as_str())]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetRole on {expected_name:?} to be served, got \
                 {status}: {read}"
            );
            assert_eq!(
                element(&read, "RoleId"),
                element(&created, "RoleId"),
                "case {case:?}: expected the created role to be the one read back, got {read}"
            );
            let expected_path = format!("/aws-service-role/{service_principal}/");
            assert_eq!(
                element(&read, "Path"),
                expected_path,
                "case {case:?}: expected the reserved path {expected_path:?}, got {:?}",
                element(&read, "Path")
            );
        }
    }
}

/// RULE, as the catalog invariant behind it: whether a suffix is accepted is a property of a
/// service AWS publishes a service-linked role for, so every principal named as taking one is a
/// principal the registry carries, and no principal is named twice.
#[test]
fn every_service_that_takes_a_suffix_is_a_registered_service() {
    let mut seen: Vec<String> = Vec::new();
    for service_principal in state::SERVICE_PRINCIPALS_TAKING_A_CUSTOM_SUFFIX {
        assert!(
            state::published_service_linked_role_name(service_principal).is_some(),
            "case {service_principal:?}: expected the registry to publish a role for it"
        );
        assert!(
            state::service_linked_role_accepts_custom_suffix(service_principal),
            "case {service_principal:?}: the lookup must answer for a listed principal"
        );
        // A principal is a DNS-style name, so the lookup is case-folded and the uniqueness
        // of the list is too.
        let key = service_principal.to_ascii_lowercase();
        assert!(
            !seen.contains(&key),
            "case {service_principal:?}: expected one entry per service, got a repeat"
        );
        assert!(
            state::service_linked_role_accepts_custom_suffix(&service_principal.to_uppercase()),
            "case {service_principal:?}: an upper-cased spelling addresses the same service"
        );
        seen.push(key);
    }
}
