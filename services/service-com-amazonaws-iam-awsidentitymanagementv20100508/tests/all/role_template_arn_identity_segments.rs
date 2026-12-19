// SPDX-License-Identifier: CC0-1.0

//! What a role template's ARN IDENTITY may spell, end to end over the awsQuery wire.
//!
//! RULE: the identity a role-template ARN carries after `role-template/` is the publisher's
//! handle on the template, so how many slash-separated segments it spells is no part of the
//! ARN's FORM: a value under the `aws` publisher whose identity ends in
//! `<template name>:<major version>` addresses a role template whatever precedes that name, and
//! one the service resolves no template at is a referenced entity that does not exist (HTTP 404,
//! awsQuery code `NoSuchEntity`) rather than a value the member cannot take (HTTP 400,
//! `ValidationError`). Both operations that resolve a template by its ARN answer that absence
//! with the sentence measured for them: `AcquireRole` with `Role template not found: <the ARN
//! the request supplied>`, creating nothing, and `GetRoleTemplateVersion` with `Role Template
//! <that ARN> cannot be found.`
//!
//! The segment count is not a field of this API: `managedByValueType` and
//! `roleTemplateNameType` (`smithy_query(query="shape", shape="RoleTemplateVersion")`) bound the
//! publishing service and the template's own name, and `AcquireRole$TemplateArn` is an `arnType`
//! bounded only in length (20..2048) (`smithy_query(query="operation",
//! operation="AcquireRole")`), so nothing in the model makes an identity of one segment, or of
//! three, a shape the member refuses. What the ARN addresses is settled by the lookup.
//!
//! Rows differ along what the rule generalises over: how many segments the identity spells (one,
//! two, three, four), which part of it nothing publishes, the major version, and the length, up
//! to the published maximum of a template's own name. The contrast rows live beside this suite:
//! `tests/all/role_template_render_refusals.rs` holds the forms that really are refused as
//! unreadable, and `tests/all/role_template_version_reads.rs` the read's own enumeration.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns; `acquire`, `seed`,
//! `template` and `held_roles` are the ones `tests/all/role_template_acquisition.rs` owns.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_template_acquisition::{
    DEFAULT_MINOR_VERSION, TEMPLATE_ARN, acquire, held_roles, seed, template,
};
use crate::user_lifecycle::{account_id, call, element, error_code, router_with_engine};

/// The published bounds of `arnType`, the type `TemplateArn` is carried through: "len 20..2048"
/// (`smithy_query(query="operation", operation="AcquireRole")`).
const MIN_ARN_CHARACTERS: usize = 20;
const MAX_ARN_CHARACTERS: usize = 2048;

/// The published maximum of a role template's own NAME: "`TemplateName`
/// (roleTemplateNameType, len 1..128)" (`smithy_query(query="shape",
/// shape="RoleTemplateVersion")`).
const MAX_TEMPLATE_NAME_CHARACTERS: usize = 128;

/// One `GetRoleTemplateVersion` call, the other operation that resolves a template by its ARN.
async fn read_version(router: &MultiServiceRouter, template_arn: &str) -> (u16, String) {
    call(
        router,
        "GetRoleTemplateVersion",
        &[("TemplateArn", template_arn)],
    )
    .await
}

/// RULE: an identity of any number of segments is resolved rather than refused as a value the
/// member cannot take, so an ARN nothing publishes a template at is the missing entity — for
/// the acquisition and for the read alike — and the acquisition creates nothing.
#[tokio::test]
async fn an_identity_of_any_segment_count_is_resolved_rather_than_refused_as_a_bad_value() {
    let longest_name = format!(
        "arn:aws:iam::aws:role-template/{}:1",
        "N".repeat(MAX_TEMPLATE_NAME_CHARACTERS)
    );
    let rows: Vec<(&str, String)> = vec![
        (
            "the template's name alone",
            "arn:aws:iam::aws:role-template/NeverPublished:1".to_string(),
        ),
        (
            "the template's name alone at a higher major version",
            "arn:aws:iam::aws:role-template/NeverPublished:12".to_string(),
        ),
        (
            "the held template's name with its publishing service dropped",
            "arn:aws:iam::aws:role-template/PartnerDeployment:1".to_string(),
        ),
        (
            "a name on its published maximum with no publishing service before it",
            longest_name,
        ),
        (
            "a publishing service and a name nothing publishes",
            "arn:aws:iam::aws:role-template/nowhere.amazonaws.com/NeverPublished:1".to_string(),
        ),
        (
            "the held template's identity with a further segment in front of its name",
            "arn:aws:iam::aws:role-template/partner.amazonaws.com/team/PartnerDeployment:1"
                .to_string(),
        ),
        (
            "an identity of four segments",
            "arn:aws:iam::aws:role-template/partner.amazonaws.com/team/eu/PartnerDeployment:1"
                .to_string(),
        ),
    ];

    for (case, template_arn) in rows {
        let length = template_arn.chars().count();
        assert!(
            (MIN_ARN_CHARACTERS..=MAX_ARN_CHARACTERS).contains(&length),
            "case {case:?}: the row must sit inside the published bounds of arnType \
             ({MIN_ARN_CHARACTERS}..={MAX_ARN_CHARACTERS}), got {length}"
        );

        let (router, engine) = router_with_engine();
        // The account holds a template under the identity the publisher spells, so what each
        // row isolates is the identity the REQUEST spells rather than an empty catalog.
        seed(&engine, TEMPLATE_ARN, &template(DEFAULT_MINOR_VERSION));
        let before = held_roles(&engine);

        let (status, body) =
            acquire(&router, None, &template_arn, None, &[("Team", &["Alpha"])]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the missing template to be refused 404, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            format!("Role template not found: {template_arn}"),
            "case {case:?}: the refusal must name the template the request addressed, got {:?}",
            element(&body, "Message")
        );
        assert_eq!(
            held_roles(&engine),
            before,
            "case {case:?}: a refused acquisition creates no role, got {:?}",
            held_roles(&engine)
        );

        // The same identity read by the other operation that resolves a template by its ARN.
        let (status, read) = read_version(&router, &template_arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the read of the missing template to be refused 404, got \
             {status}: {read}"
        );
        assert_eq!(
            error_code(&read),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity from the read, got {:?}: {read}",
            error_code(&read)
        );
        assert_eq!(
            element(&read, "Message"),
            format!("Role Template {template_arn} cannot be found."),
            "case {case:?}: the read's refusal must name the template asked about, got {:?}",
            element(&read, "Message")
        );

        // The positive control: the identity the publisher DOES spell still resolves on the
        // same router, so each refusal above comes from the lookup rather than from a reader
        // refusing every call.
        let (status, served) =
            acquire(&router, None, TEMPLATE_ARN, None, &[("Team", &["Alpha"])]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the held template must still be served, got {status}: {served}"
        );
    }
}

/// RULE, the other side: an identity of a single segment is one a template can be HELD under,
/// so an acquisition addressing it creates the role the template describes and the reads report
/// it afterwards — the ARN is carried into the lookup rather than read for a shape it has to
/// take.
#[tokio::test]
async fn a_template_held_under_a_single_segment_identity_is_acquired_from() {
    let (router, engine) = router_with_engine();
    const SINGLE_SEGMENT_ARN: &str = "arn:aws:iam::aws:role-template/PartnerDeployment:1";
    seed(&engine, SINGLE_SEGMENT_ARN, &template(DEFAULT_MINOR_VERSION));

    let (status, body) = acquire(
        &router,
        None,
        SINGLE_SEGMENT_ARN,
        None,
        &[("Team", &["Alpha"])],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the held template to be acquired, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "RoleName"),
        "Partner-Alpha-Deploy",
        "expected the rendered role name, got {:?}",
        element(&body, "RoleName")
    );

    // The round trip: the role the acquisition answered with is the one the read reports, and
    // it names the template it was created from.
    let (status, read) = call(&router, "GetRole", &[("RoleName", "Partner-Alpha-Deploy")]).await;
    assert_eq!(
        status, 200,
        "the created role must be readable, got {status}: {read}"
    );
    assert_eq!(
        element(&read, "Arn"),
        format!(
            "arn:aws:iam::{}:role/partners/Alpha/Partner-Alpha-Deploy",
            account_id()
        ),
        "expected the role's ARN at the rendered path, got {:?}",
        element(&read, "Arn")
    );
    assert_eq!(
        element(&read, "TemplateArn"),
        SINGLE_SEGMENT_ARN,
        "expected the role to name the template it was created from, got {:?}",
        element(&read, "TemplateArn")
    );

    // And the read of that template version resolves the same identity.
    let (status, version) = read_version(&router, SINGLE_SEGMENT_ARN).await;
    assert_eq!(
        status, 200,
        "the held template version must be readable, got {status}: {version}"
    );
    assert_eq!(
        element(&version, "TemplateName"),
        "PartnerDeployment",
        "expected the read to report the held template, got {:?}",
        element(&version, "TemplateName")
    );
}
