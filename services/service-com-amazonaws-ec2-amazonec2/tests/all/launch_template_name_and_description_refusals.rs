// SPDX-License-Identifier: CC0-1.0

//! The refusals EC2 words for the two caller-chosen TEXTS a launch-template request carries:
//! the NAME it names a template by and the DESCRIPTION it gives a version.
//!
//! RULE 1: a launch template name outside the rule the modelled `LaunchTemplateName` publishes
//! — `@length` 3..128 and `@pattern` `^[a-zA-Z0-9\(\)\.\-/_]+$`
//! (`smithy_query(query="shape",shape="LaunchTemplateName")`) — is no launch template name at
//! all, so EC2 refuses it with HTTP 400, its own code
//! `InvalidLaunchTemplateName.MalformedException` and the one sentence that states the whole
//! rule, whichever half of the rule the name failed and whichever operation carried the name.
//!
//! RULE 2: a version description longer than the modelled `VersionDescription` takes (`@length`
//! 0..255) is a parameter carrying a value the service cannot use, which EC2 refuses with HTTP
//! 400, its own `InvalidParameterValue` and a fixed sentence stating the ceiling — echoing no
//! part of the description back.
//!
//! The rows span what each rule generalises over: which operation carried the value, whether
//! the name is named alone or as one element of a list of names, which HALF of the name rule
//! the value failed (length below the minimum, length above the maximum, a character outside
//! the set), and how far past the ceiling a description runs. A value INSIDE each rule is
//! served — a good name reaches the operation's own resolution and a description of exactly the
//! modelled maximum round-trips through the version it describes — so each refusal is about the
//! value under test rather than about the request around it.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// An AMI id of the published printed form, so a create under test is refused for the text it
/// carries rather than for the image its launch parameters name.
const AN_AMI: &str = "ami-00000000000000002";

/// EC2's code for a value that is no launch template name at all.
const MALFORMED_NAME_CODE: &str = "InvalidLaunchTemplateName.MalformedException";

/// EC2's sentence for that refusal, written here rather than read from the service so the suite
/// pins the WIRE text.
const MALFORMED_NAME_MESSAGE: &str =
    "A launch template name must be between 3 and 128 characters, and may contain letters, \
     numbers, and the following characters: - ( ) . / _.";

/// EC2's code for a version description the service cannot use.
const DESCRIPTION_CODE: &str = "InvalidParameterValue";

/// EC2's sentence for a version description past the ceiling, pinned as wire text the same way.
const DESCRIPTION_MESSAGE: &str =
    "Launch template version description must be less than 256 characters.";

/// A name the rule admits, used wherever a row needs a good name beside the value under test.
const A_GOOD_NAME: &str = "name.rule-suite_(1)";

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// The emulator every call here is made against: the shared harness's router, with this
/// service mounted on one engine.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One call, as its HTTP status and body.
async fn op(router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Assert one refusal: HTTP 400, EC2's code and the exact sentence it carries.
async fn refused(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    expected_code: &str,
    expected_message: &str,
) {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, expected_code,
        "case {case:?}: expected the code {expected_code:?} from {action}, got {code:?} in {body}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, expected_message,
        "case {case:?}: expected the message {expected_message:?} from {action}, got {message:?}"
    );
}

/// The requests that carry a launch template NAME, each as the parameters it needs beside the
/// name under test: the operation, the parameter the name arrives under, and the rest of the
/// request.
fn name_carrying_requests(name: &str) -> Vec<(&'static str, Vec<(String, String)>)> {
    vec![
        (
            "CreateLaunchTemplate",
            vec![
                p("LaunchTemplateName", name),
                p("LaunchTemplateData.ImageId", AN_AMI),
            ],
        ),
        (
            "CreateLaunchTemplateVersion",
            vec![
                p("LaunchTemplateName", name),
                p("LaunchTemplateData.ImageId", AN_AMI),
            ],
        ),
        ("DeleteLaunchTemplate", vec![p("LaunchTemplateName", name)]),
        (
            "DeleteLaunchTemplateVersions",
            vec![
                p("LaunchTemplateName", name),
                p("LaunchTemplateVersion.1", "1"),
            ],
        ),
        (
            "DescribeLaunchTemplateVersions",
            vec![p("LaunchTemplateName", name)],
        ),
        (
            "ModifyLaunchTemplate",
            vec![p("LaunchTemplateName", name), p("SetDefaultVersion", "1")],
        ),
        // The one operation that names SEVERAL templates: each element of the list targets the
        // same modelled name.
        (
            "DescribeLaunchTemplates",
            vec![p("LaunchTemplateName.1", name)],
        ),
    ]
}

/// RULE 1: every operation that names a launch template BY NAME refuses a name outside the
/// modelled rule with EC2's own malformed-name code and the one sentence that states the rule,
/// whichever half of the rule the name failed.
#[tokio::test]
async fn a_name_outside_the_rule_earns_one_code_and_one_sentence() {
    let router = emulator();

    // (case, the name the request sends) — both halves of the rule and both edges of the
    // length, read against the bounds the model publishes rather than against one recorded
    // value.
    let names: &[(&str, String)] = &[
        ("one character short of the minimum", "ab".to_string()),
        ("a single character", "a".to_string()),
        ("one character past the maximum", "n".repeat(129)),
        ("far past the maximum", "n".repeat(1_000)),
        ("a space, which the set does not admit", "a b".to_string()),
        ("an asterisk", "web*tier".to_string()),
        ("a non-ASCII letter", "naïve".to_string()),
    ];

    for (case, name) in names {
        for (action, params) in name_carrying_requests(name) {
            let case = format!("{case} on {action}");
            refused(
                &router,
                &case,
                action,
                &params,
                MALFORMED_NAME_CODE,
                MALFORMED_NAME_MESSAGE,
            )
            .await;
        }
    }
}

/// RULE 1, the other side: a name the rule admits is NOT refused as malformed — it reaches the
/// operation's own resolution, which answers for the template the name does or does not
/// resolve to. So the refusal above is about the name's form, not about naming a template.
#[tokio::test]
async fn a_name_inside_the_rule_reaches_the_operations_own_resolution() {
    let router = emulator();

    // The create is served under a good name, so the account holds one template.
    let (status, body) = op(
        &router,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", A_GOOD_NAME),
            p("LaunchTemplateData.ImageId", AN_AMI),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "a name inside the rule: expected HTTP 200 from CreateLaunchTemplate, got {status} with \
         body {body}"
    );
    assert_eq!(
        element(&body, "launchTemplateName").as_deref(),
        Some(A_GOOD_NAME),
        "a name inside the rule: the created template reports the name it was given, got {body}"
    );

    // Every other operation that takes a name resolves a well-formed name it holds no template
    // for as absent rather than as malformed.
    let absent = "no.such.template";
    for (action, params) in name_carrying_requests(absent) {
        if action == "CreateLaunchTemplate" {
            continue;
        }
        let case = format!("a well-formed name no template carries on {action}");
        let (status, body) = op(&router, action, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_ne!(
            code, MALFORMED_NAME_CODE,
            "case {case:?}: a well-formed name is not malformed, got {code:?} in {body}"
        );
    }
}

/// RULE 2: both writes that create a launch template version refuse a description past the
/// ceiling with EC2's own parameter-value code and the fixed sentence stating it, and serve one
/// of exactly the modelled maximum length.
#[tokio::test]
async fn a_version_description_past_the_ceiling_is_refused_and_one_at_it_is_served() {
    let router = emulator();

    // A template the version create can add to, created with a description the rule admits.
    let longest = "d".repeat(255);
    let (status, body) = op(
        &router,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", A_GOOD_NAME),
            p("LaunchTemplateData.ImageId", AN_AMI),
            p("VersionDescription", longest.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "a description of the published maximum: expected HTTP 200, got {status} with body {body}"
    );

    // Round trip: the description the create was given is the one its version reports back.
    let (status, described) = op(
        &router,
        "DescribeLaunchTemplateVersions",
        &[p("LaunchTemplateName", A_GOOD_NAME)],
    )
    .await;
    assert_eq!(
        status, 200,
        "the described versions: expected HTTP 200, got {status} with body {described}"
    );
    assert_eq!(
        element(&described, "versionDescription").as_deref(),
        Some(longest.as_str()),
        "a description of the published maximum round-trips through the version it describes, \
         got {described}"
    );

    // (case, the description the request sends) — one past the ceiling and far past it.
    let descriptions: &[(&str, String)] = &[
        ("one character past the maximum", "d".repeat(256)),
        ("far past the maximum", "d".repeat(4_000)),
    ];
    for (case, description) in descriptions {
        for action in ["CreateLaunchTemplate", "CreateLaunchTemplateVersion"] {
            let case = format!("{case} on {action}");
            // A name the rule admits, so the refusal is about the description: the create uses
            // a fresh name and the version create the template made above.
            let name = if action == "CreateLaunchTemplate" {
                "description.probe"
            } else {
                A_GOOD_NAME
            };
            refused(
                &router,
                &case,
                action,
                &[
                    p("LaunchTemplateName", name),
                    p("LaunchTemplateData.ImageId", AN_AMI),
                    p("VersionDescription", description.as_str()),
                ],
                DESCRIPTION_CODE,
                DESCRIPTION_MESSAGE,
            )
            .await;
        }
    }
}
