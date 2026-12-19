// SPDX-License-Identifier: CC0-1.0

//! What `AcquireRole` refuses before it creates anything: a `TemplateArn` whose FORM is no
//! role template's ARN, a rendering the request's `ReplacementValues` cannot fill, a rendered
//! inline policy the IAM policy language does not define, and a rendered name the account
//! already holds a role under from outside the addressed template.
//!
//! The rules asserted here, each over a TABLE whose rows differ along what the rule
//! generalises over:
//!
//! 1. `arnType` bounds only the length (20..2048), so the FORM of the value supplied for "the
//!    Amazon Resource Name (ARN) of the role template" (`AcquireRole$TemplateArn`) is read
//!    before anything is resolved: a value that is not
//!    `arn:<partition>:iam::aws:role-template/<identity>:<major version>` is a value the member
//!    cannot take rather than a template that happens to be missing, so it is refused with the
//!    query protocol's validation fault (HTTP 400, code `ValidationError`) stating IAM's
//!    unparseable-ARN sentence, which quotes nothing of the value. How many segments the
//!    identity spells is no part of that form, which is the rule
//!    `tests/all/role_template_arn_identity_segments.rs` holds.
//! 2. A template is rendered from the values the call resolves for its parameters — the ones
//!    the request supplies, and otherwise the parameter's published default
//!    (`ParameterDefinition$DefaultValue`, "the value that the service uses for the parameter
//!    when you do not supply one") — so a parameter nothing resolves a value for fails the
//!    render, and so does a value supplied under a name the template defines no parameter
//!    under. Both are "an invalid or out-of-range value … supplied for an input parameter":
//!    HTTP 400, code `InvalidInput`.
//! 3. How many of `ReplacementValueEntry$Values`' values a parameter takes is the parameter's
//!    own `Type`: a list type (`StringList`, `NumberList`, `ArnList`) takes the list, and
//!    every other type takes exactly one value, so several values for one of those fails the
//!    render too.
//! 4. The inline policies a template embeds are rendered per acquisition, and a rendered
//!    document is held to the same IAM policy language every operation embedding one holds it
//!    to — a resource named neither by ARN nor by the wildcard among them. The fault is in the
//!    values the request supplied, so the refusal is `InvalidInput` naming the embedded policy
//!    the rendering broke.
//! 5. A rendered name the account already holds a role under that the addressed template
//!    version did not create is the modelled name conflict (HTTP 409, code `NameConflict`),
//!    whose message is fixed text.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns; `acquire`, `seed`,
//! `template` and `held_roles` are the ones `tests/all/role_template_acquisition.rs` owns.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::ParameterDefinition;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::role_template_acquisition::{
    DEFAULT_MINOR_VERSION, TEMPLATE_ARN, acquire, held_roles, seed, template,
};
use crate::user_lifecycle::{account_id, call, element, elements, error_code, router_with_engine};

/// The sentence a value that is no role template's ARN is refused with, written out here
/// rather than read from the implementation's constant so a reworded constant fails here
/// instead of agreeing with itself. Its value slot renders empty, which is the two spaces
/// after the colon.
const ARN_NOT_PARSEABLE: &str = "Invalid ARN:  Could not be parsed!";

/// The published maximum of a role template's own NAME: "`TemplateName`
/// (roleTemplateNameType, len 1..128)" (`smithy_query(query="shape",
/// shape="RoleTemplateVersion")`).
const MAX_TEMPLATE_NAME_CHARACTERS: usize = 128;

/// The published maximum of the PUBLISHING SERVICE's identifier: "`ManagedByValue`
/// (managedByValueType, len 1..128)" (`smithy_query(query="shape",
/// shape="RoleTemplateVersion")`).
const MAX_MANAGED_BY_VALUE_CHARACTERS: usize = 128;

/// The ARN the AWS Secrets Manager rotation template is published under, whose embedded
/// policy names the encryption key the acquisition parameterises.
///
/// SOURCE: `state::PUBLISHED_ROLE_TEMPLATES`, as `PublishedRoleTemplate::arn` spells an entry.
const ROTATION_TEMPLATE_ARN: &str =
    "arn:aws:iam::aws:role-template/secretsmanager.amazonaws.com/AWSSecretsManagerRotationRoleTemplate:1";

/// The inline policy that template embeds in the roles it creates.
const ROTATION_POLICY_NAME: &str = "SecretRotationPermissionPolicy";

/// A customer managed key's ARN, the value the rotation template's embedded policy names as
/// the resource of its key statement.
const KEY_ARN: &str = "arn:aws:kms:us-east-1:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab";

/// The replacement values the rotation template renders a role from, beside the one a row
/// varies: the role's name, the account whose secrets it rotates and the Region it rotates
/// them in.
fn rotation_values(
    role_name: &'static [&'static str],
) -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        ("RoleName", role_name),
        ("accountId", &["111122223333"]),
        ("region", &["us-east-1"]),
    ]
}

/// RULE 1: a `TemplateArn` outside the form a role template's ARN takes is refused with the
/// query protocol's validation fault and IAM's unparseable-ARN sentence, before any template
/// is resolved and before any role is created.
#[tokio::test]
async fn a_template_arn_outside_the_role_template_form_is_refused_as_unreadable() {
    // Rows differ along HOW the value misses the form: not an ARN at all, another service's
    // namespace, another resource type, a Region where a role template carries none, an
    // account field that is not the publisher, a missing major version, a major version that
    // is no positive integer, and a missing name — on the published minimum length of
    // `arnType` as well, which the form itself cannot reach. (A value whose identity merely
    // spells fewer or more SEGMENTS than the catalog does takes the form and is resolved —
    // `tests/all/role_template_arn_identity_segments.rs` is the rule for it.)
    let rows: Vec<(&str, String)> = vec![
        ("no ARN at all", "not-an-arn-but-long-enough".to_string()),
        (
            "a value on the published minimum length of arnType",
            "arn:aws:iam:::rt/aaa".to_string(),
        ),
        (
            "a well-formed ARN of another service",
            "arn:aws:s3:::role-template/partner.amazonaws.com/PartnerDeployment:1".to_string(),
        ),
        (
            "an IAM ARN naming another resource type",
            "arn:aws:iam::aws:policy/partner.amazonaws.com/PartnerDeployment:1".to_string(),
        ),
        (
            "a role template ARN carrying a Region",
            "arn:aws:iam:us-east-1:aws:role-template/partner.amazonaws.com/PartnerDeployment:1"
                .to_string(),
        ),
        (
            "an account field that is not the publisher",
            format!(
                "arn:aws:iam::{}:role-template/partner.amazonaws.com/PartnerDeployment:1",
                account_id()
            ),
        ),
        (
            "no major version",
            "arn:aws:iam::aws:role-template/partner.amazonaws.com/PartnerDeployment".to_string(),
        ),
        (
            "no major version, under a publisher nothing publishes, with a long name",
            format!(
                "arn:aws:iam::aws:role-template/absentprincipal/{}",
                "abcdefghijklmnop".repeat(7) + "ab"
            ),
        ),
        (
            "a major version with a leading zero",
            "arn:aws:iam::aws:role-template/partner.amazonaws.com/PartnerDeployment:01".to_string(),
        ),
        (
            "a major version that is no number",
            "arn:aws:iam::aws:role-template/partner.amazonaws.com/PartnerDeployment:latest"
                .to_string(),
        ),
        (
            "an empty template name",
            "arn:aws:iam::aws:role-template/partner.amazonaws.com/:1".to_string(),
        ),
        (
            "a template name one character past its published maximum",
            format!(
                "arn:aws:iam::aws:role-template/partner.amazonaws.com/{}:1",
                "N".repeat(MAX_TEMPLATE_NAME_CHARACTERS + 1)
            ),
        ),
        (
            "a publishing service one character past its published maximum",
            format!(
                "arn:aws:iam::aws:role-template/{}/PartnerDeployment:1",
                "p".repeat(MAX_MANAGED_BY_VALUE_CHARACTERS + 1)
            ),
        ),
    ];

    for (case, template_arn) in rows {
        let (router, engine) = router_with_engine();
        // The account holds a template, so what is asserted is the reading of the VALUE
        // rather than a reader that refuses every call.
        seed(&engine, TEMPLATE_ARN, &template(DEFAULT_MINOR_VERSION));
        let before = held_roles(&engine);

        let (status, body) =
            acquire(&router, None, &template_arn, None, &[("Team", &["Alpha"])]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the value to be refused, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationError",
            "case {case:?}: expected ValidationError, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            ARN_NOT_PARSEABLE,
            "case {case:?}: expected {ARN_NOT_PARSEABLE:?}, got {:?}",
            element(&body, "Message")
        );
        assert_eq!(
            held_roles(&engine),
            before,
            "case {case:?}: a refused call creates no role, got {:?}",
            held_roles(&engine)
        );

        // The positive control: the ARN the account's own template is held under still
        // resolves on the same router, so the refusals above come from reading the value.
        let (status, body) =
            acquire(&router, None, TEMPLATE_ARN, None, &[("Team", &["Alpha"])]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the held template must still resolve, got {status}: {body}"
        );
    }

    // The bounds themselves: an identity ON the published lengths is one the parser READS, so
    // it reaches the lookup and is answered as the template the account does not hold.
    for (case, at_the_maximum) in [
        (
            "a template name on its published maximum",
            format!(
                "arn:aws:iam::aws:role-template/partner.amazonaws.com/{}:1",
                "N".repeat(MAX_TEMPLATE_NAME_CHARACTERS)
            ),
        ),
        (
            "a publishing service on its published maximum",
            format!(
                "arn:aws:iam::aws:role-template/{}/PartnerDeployment:1",
                "p".repeat(MAX_MANAGED_BY_VALUE_CHARACTERS)
            ),
        ),
    ] {
        let (router, _engine) = router_with_engine();
        let (status, body) =
            acquire(&router, None, &at_the_maximum, None, &[("Team", &["Alpha"])]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a value on the published maximum is read rather than refused, got \
             {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity for a readable ARN nothing publishes a \
             template at, got {:?}",
            error_code(&body)
        );
    }
}

/// RULE 2, the third half: a replacement value that carries nothing — empty, or whitespace
/// only — supplies the parameter no value at all, so the render fails naming that parameter.
#[tokio::test]
async fn a_blank_replacement_value_fails_the_render() {
    // Rows differ along what the blank value is made of, and along whether the blank sits on a
    // single-valued parameter or among a list parameter's values.
    let blanks = ["", " ", "   ", "\t"];
    for blank in blanks {
        let case = format!("a required parameter supplied as {blank:?}");
        let (router, engine) = router_with_engine();
        seed(&engine, TEMPLATE_ARN, &template(DEFAULT_MINOR_VERSION));
        let before = held_roles(&engine);

        let (status, body) =
            acquire(&router, None, TEMPLATE_ARN, None, &[("Team", &[blank])]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInput",
            "case {case:?}: expected InvalidInput, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            "Failed to render template: Replacement value for parameter 'Team' must not be \
             null or blank",
            "case {case:?}: the refusal must name the parameter, got {:?}",
            element(&body, "Message")
        );
        assert_eq!(
            held_roles(&engine),
            before,
            "case {case:?}: a refused call creates no role, got {:?}",
            held_roles(&engine)
        );
    }

    // A blank among a LIST parameter's values is the same missing value: every value the
    // parameter is rendered with has to be one.
    let (router, engine) = router_with_engine();
    seed(&engine, TEMPLATE_ARN, &template(DEFAULT_MINOR_VERSION));
    let (status, body) = acquire(
        &router,
        None,
        TEMPLATE_ARN,
        None,
        &[("Team", &["Alpha"]), ("Regions", &["eu-west-1", ""])],
    )
    .await;
    assert_eq!(
        status, 400,
        "a blank among a list parameter's values must be refused, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "Message"),
        "Failed to render template: Replacement value for parameter 'Regions' must not be \
         null or blank",
        "the refusal must name the list parameter, got {:?}",
        element(&body, "Message")
    );

    // An entry carrying NO value at all is refused before the render is reached: `Values` is
    // `@required` on `ReplacementValueEntry`, so the model-level walk answers it with the query
    // protocol's validation fault naming that member. Driven with the map encoding written out,
    // because the acquisition helper always writes a value per entry.
    let (router, engine) = router_with_engine();
    seed(&engine, TEMPLATE_ARN, &template(DEFAULT_MINOR_VERSION));
    let before = held_roles(&engine);
    let (status, body) = call(
        &router,
        "AcquireRole",
        &[
            ("TemplateArn", TEMPLATE_ARN),
            ("ReplacementValues.entry.1.key", "Team"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "an entry carrying no value must be refused, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationError",
        "expected the required member's own refusal, got {:?}: {body}",
        error_code(&body)
    );
    assert!(
        element(&body, "Message").contains("replacementValues.Team.member.values"),
        "the refusal must name the member nothing was supplied for, got {:?}",
        element(&body, "Message")
    );
    assert_eq!(
        held_roles(&engine),
        before,
        "a refused call creates no role, got {:?}",
        held_roles(&engine)
    );
}

/// RULE 2: every parameter a published template defines as required is one the render has to
/// resolve a value for, so leaving any one of them unsupplied fails the render and names that
/// parameter.
///
/// Rows are EVERY required parameter of EVERY entry of the published catalog
/// (`state::PUBLISHED_ROLE_TEMPLATES`), so an entry added to the catalog is covered without
/// touching this suite, and the catalog's own parameter definitions are the source of what is
/// expected.
#[tokio::test]
async fn a_parameter_the_render_resolves_no_value_for_fails_the_render() {
    for published in state::PUBLISHED_ROLE_TEMPLATES {
        let required: Vec<&str> = published
            .parameters
            .iter()
            .filter(|parameter| parameter.is_required)
            .map(|parameter| parameter.name)
            .collect();
        assert!(
            !required.is_empty(),
            "template {:?}: the catalog entry must define what a caller supplies",
            published.template_name
        );

        for omitted in &required {
            let case = format!("{} without {omitted}", published.template_name);
            let (router, engine) = router_with_engine();
            let before = held_roles(&engine);

            // Every required parameter but the omitted one is supplied, so what fails the
            // render is that ONE parameter rather than the whole map being absent.
            let supplied: Vec<(&str, &[&str])> = required
                .iter()
                .filter(|name| name != &omitted)
                .map(|name| (*name, ["a-value"].as_slice()))
                .collect();
            let (status, body) =
                acquire(&router, None, &published.arn(), None, &supplied).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidInput",
                "case {case:?}: expected InvalidInput, got {:?}: {body}",
                error_code(&body)
            );
            assert_eq!(
                element(&body, "Message"),
                format!("Failed to render template: Parameter '{omitted}' not found."),
                "case {case:?}: the refusal must name the parameter nothing resolved, got {:?}",
                element(&body, "Message")
            );
            assert_eq!(
                held_roles(&engine),
                before,
                "case {case:?}: a refused call creates no role, got {:?}",
                held_roles(&engine)
            );
        }
    }
}

/// The replacement values one row of a table drives an acquisition with, as the awsQuery map
/// encoding carries them.
type Values<'a> = Vec<(&'a str, &'a [&'a str])>;

/// RULE 2, the other half: a value supplied under a name the template defines no parameter
/// under substitutes nowhere, so the render fails naming that name.
#[tokio::test]
async fn a_value_for_a_name_the_template_does_not_define_fails_the_render() {
    // Rows differ along the name supplied (one no template defines, one another template
    // defines, one differing from a defined name only in case) and along which template is
    // addressed.
    let rows: Vec<(&str, &str, Values<'_>, &str)> = vec![
        (
            "a name no template defines",
            TEMPLATE_ARN,
            vec![("Team", ["Alpha"].as_slice()), ("retentionDays", &["30"])],
            "retentionDays",
        ),
        (
            "a name another template defines",
            TEMPLATE_ARN,
            vec![("Team", ["Alpha"].as_slice()), ("accountId", &["111122223333"])],
            "accountId",
        ),
        (
            "a defined name in another case",
            TEMPLATE_ARN,
            vec![("Team", ["Alpha"].as_slice()), ("TEAM", &["Beta"])],
            "TEAM",
        ),
        (
            "a name the published rotation template does not define",
            ROTATION_TEMPLATE_ARN,
            vec![
                ("RoleName", ["rotation-role"].as_slice()),
                ("accountId", &["111122223333"]),
                ("region", &["us-east-1"]),
                ("bucketName", &["a-bucket"]),
            ],
            "bucketName",
        ),
    ];

    for (case, template_arn, values, unrecognized) in rows {
        let (router, engine) = router_with_engine();
        seed(&engine, TEMPLATE_ARN, &template(DEFAULT_MINOR_VERSION));
        let before = held_roles(&engine);

        let (status, body) = acquire(&router, None, template_arn, None, &values).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInput",
            "case {case:?}: expected InvalidInput, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            format!("Failed to render template: Unrecognized parameter: {unrecognized}"),
            "case {case:?}: the refusal must name the parameter it does not recognise, got {:?}",
            element(&body, "Message")
        );
        assert_eq!(
            held_roles(&engine),
            before,
            "case {case:?}: a refused call creates no role, got {:?}",
            held_roles(&engine)
        );
    }
}

/// RULE 3: a parameter the template defines as ONE value takes one value, and one defined as a
/// LIST takes the whole list — so the same request is refused for the single-valued parameter
/// and served for the list-valued one.
#[tokio::test]
async fn a_parameter_defined_as_one_value_takes_exactly_one_value() {
    // Rows differ along the single-valued type the parameter is defined as — the three
    // `parameterTypeType` values that are not list types (`smithy_query(query="shape",
    // shape="parameterTypeType")`) — and along how many values the request supplies: two, a
    // middle count, and the published maximum of `replacementValueListType` (1..20).
    let counts = [2usize, 5, 20];
    for single_valued in ["String", "Number", "Arn"] {
        for count in counts {
            let case = format!("{count} values for a {single_valued} parameter");
            let (router, engine) = router_with_engine();
            let mut seeded = template(DEFAULT_MINOR_VERSION);
            seeded.parameters_definition = Some(vec![ParameterDefinition {
                name: "Team".to_string(),
                r#type: single_valued.to_string(),
                sub_type: None,
                description: Some("the team the role is created for".to_string()),
                is_required: true,
                default_value: None,
                immutable: true,
            }]);
            seed(&engine, TEMPLATE_ARN, &seeded);
            let before = held_roles(&engine);

            let values: Vec<&str> = (0..count).map(|_| "Alpha").collect();
            let (status, body) =
                acquire(&router, None, TEMPLATE_ARN, None, &[("Team", &values)]).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidInput",
                "case {case:?}: expected InvalidInput, got {:?}: {body}",
                error_code(&body)
            );
            assert_eq!(
                element(&body, "Message"),
                format!("Failed to render template: Parameter Team expects single value, got {count}"),
                "case {case:?}: the refusal must name the parameter and the count, got {:?}",
                element(&body, "Message")
            );
            assert_eq!(
                held_roles(&engine),
                before,
                "case {case:?}: a refused call creates no role, got {:?}",
                held_roles(&engine)
            );
        }
    }

    // The complement: the fixture template's `Regions` parameter is a `StringList`, so the
    // same several values are what it is rendered with.
    for count in counts {
        let case = format!("{count} values for a StringList parameter");
        let (router, engine) = router_with_engine();
        seed(&engine, TEMPLATE_ARN, &template(DEFAULT_MINOR_VERSION));
        let regions: Vec<&str> = (0..count).map(|_| "eu-west-1").collect();
        let (status, body) = acquire(
            &router,
            None,
            TEMPLATE_ARN,
            None,
            &[("Team", &["Alpha"]), ("Regions", &regions)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a list parameter takes its list, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "Description"),
            format!("Deployment role for Alpha in {}", regions.join(",")),
            "case {case:?}: the rendering must carry every value, got {:?}",
            element(&body, "Description")
        );
        assert!(
            !held_roles(&engine).is_empty(),
            "case {case:?}: the served call must have created the role"
        );
    }
}

/// RULE 4: a template's embedded inline policy is rendered per acquisition and held to the IAM
/// policy language, so a replacement value that renders a resource named neither by ARN nor by
/// the wildcard is refused naming that embedded policy — and the same template, rendered with
/// a value that does name a resource, creates the role and embeds the rendered policy.
#[tokio::test]
async fn a_rendered_inline_policy_is_held_to_the_policy_language() {
    // Rows differ along how the rendered resource misses naming one: a bare word, a path, an
    // ARN-like value with no `arn:` prefix, and the wildcard spelled as part of a word.
    for value in ["not-an-arn", "key/1234abcd", "aws:kms:key", "*-key"] {
        let case = format!("a rotation encryption key named {value:?}");
        let (router, engine) = router_with_engine();
        let before = held_roles(&engine);

        let mut values = rotation_values(&["rotation-role"]);
        values.push(("kmsKeyArn", std::slice::from_ref(&value)));
        let (status, body) =
            acquire(&router, None, ROTATION_TEMPLATE_ARN, None, &values).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInput",
            "case {case:?}: expected InvalidInput, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            format!(
                "Inline policy '{ROTATION_POLICY_NAME}' failed validation: Resource {value} \
                 must be in ARN format or \"*\"."
            ),
            "case {case:?}: the refusal must name the embedded policy and the resource, got {:?}",
            element(&body, "Message")
        );
        assert_eq!(
            held_roles(&engine),
            before,
            "case {case:?}: a refused call creates no role, got {:?}",
            held_roles(&engine)
        );
    }

    // The complement, read back through the role's own readers: a value that DOES name a
    // resource renders a policy the role carries.
    let (router, _engine) = router_with_engine();
    let mut values = rotation_values(&["rotation-role"]);
    values.push(("kmsKeyArn", &[KEY_ARN]));
    let (status, body) = acquire(&router, None, ROTATION_TEMPLATE_ARN, None, &values).await;
    assert_eq!(
        status, 200,
        "the rotation template must create its role, got {status}: {body}"
    );
    let (status, listed) = call(&router, "ListRolePolicies", &[("RoleName", "rotation-role")]).await;
    assert_eq!(
        status, 200,
        "the acquired role's inline policies must be listable, got {status}: {listed}"
    );
    assert_eq!(
        elements(&listed, "member"),
        vec![ROTATION_POLICY_NAME.to_string()],
        "expected the template's embedded policy, got {:?}",
        elements(&listed, "member")
    );
    let (status, read) = call(
        &router,
        "GetRolePolicy",
        &[
            ("RoleName", "rotation-role"),
            ("PolicyName", ROTATION_POLICY_NAME),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the embedded policy must be readable, got {status}: {read}"
    );
    let document = crate::user_lifecycle::document_element(&read, "PolicyDocument");
    assert!(
        document.contains(KEY_ARN),
        "expected the rendered policy to name the key the acquisition supplied, got \
         {document:?}"
    );
    assert!(
        document.contains("arn:aws:secretsmanager:us-east-1:111122223333:secret:*"),
        "expected the rendered policy to name the account's secrets in the Region supplied, \
         got {document:?}"
    );
}

/// RULE 5: a rendered name the account already holds a role under that the addressed template
/// version did not create is the modelled name conflict, whose message is fixed text — it
/// names neither the role nor the template — and the held role is left exactly as it was.
#[tokio::test]
async fn a_name_held_by_a_role_from_outside_the_template_is_a_name_conflict() {
    // Rows differ along the casing the held role was created under (IAM entity names "are not
    // distinguished by case") and along which published template renders the name.
    let rows: Vec<(&str, &str, &str, Values<'_>)> = vec![
        (
            "the rotation template's rendered name, held exactly",
            ROTATION_TEMPLATE_ARN,
            "held-rotation-role",
            rotation_values(&["held-rotation-role"]),
        ),
        (
            "the rotation template's rendered name, held in another casing",
            ROTATION_TEMPLATE_ARN,
            "HELD-ROTATION-ROLE",
            rotation_values(&["held-rotation-role"]),
        ),
        (
            "the power-user template's rendered name",
            "arn:aws:iam::aws:role-template/iam.amazonaws.com/PowerUserRoleTemplate:1",
            "held-power-user",
            vec![
                ("AWSServiceName", ["lambda.amazonaws.com"].as_slice()),
                ("RoleName", &["held-power-user"]),
            ],
        ),
    ];

    for (case, template_arn, held_name, values) in rows {
        let (router, engine) = router_with_engine();
        let trust = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{}:root"}},"Action":"sts:AssumeRole"}}]}}"#,
            account_id()
        );
        let (status, created) = call(
            &router,
            "CreateRole",
            &[
                ("RoleName", held_name),
                ("AssumeRolePolicyDocument", trust.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the fixture CreateRole must succeed, got {status}: {created}"
        );
        let held_role_id = element(&created, "RoleId");
        let before = held_roles(&engine);

        let (status, body) = acquire(&router, None, template_arn, None, &values).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NameConflict",
            "case {case:?}: expected NameConflict, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            "A role with this name already exists in the account but was not created from \
             this template. Choose a different role name, or remove the existing role if it \
             is no longer needed.",
            "case {case:?}: expected the fixed conflict sentence, got {:?}",
            element(&body, "Message")
        );
        assert_eq!(
            held_roles(&engine),
            before,
            "case {case:?}: a refused call creates no role, got {:?}",
            held_roles(&engine)
        );

        // The role the account already held is untouched: same id, and still no template of
        // its own ("this member is present only for roles created with AcquireRole").
        let (status, read) = call(&router, "GetRole", &[("RoleName", held_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the held role must still be readable, got {status}: {read}"
        );
        assert_eq!(
            element(&read, "RoleId"),
            held_role_id,
            "case {case:?}: the held role must be the one the account had, got {:?}",
            element(&read, "RoleId")
        );
        assert!(
            elements(&read, "TemplateArn").is_empty(),
            "case {case:?}: the held role was created by hand, so it names no template, got \
             {:?}",
            elements(&read, "TemplateArn")
        );
    }
}
