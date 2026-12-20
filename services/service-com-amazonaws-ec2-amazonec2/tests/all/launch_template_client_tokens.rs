// SPDX-License-Identifier: CC0-1.0

//! What one launch-template `ClientToken` claims, driven end to end over the wire the service
//! speaks (`ec2Query`) through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test, for every launch-template operation whose `ClientToken` carries
//! `@idempotencyToken` — `CreateLaunchTemplate`, `CreateLaunchTemplateVersion` and
//! `ModifyLaunchTemplate`
//! (`smithy_query(query="operation",operation="CreateLaunchTemplate,CreateLaunchTemplateVersion,ModifyLaunchTemplate")`):
//!
//! 1. A token names the ONE request it was spent on. A repeat of that request — the same token
//!    with the same parameters — is ANSWERED with what the first one answered and acts no second
//!    time: no second template, no second version, and no modification re-applied over what
//!    another call has since set.
//! 2. The same token carrying DIFFERENT parameters is not that request at all, so it is refused
//!    HTTP 400 `IdempotentParameterMismatch` and nothing is written — whichever parameter
//!    differs.
//! 3. A request carrying another token, or none, is a request of its own and is applied.
//!
//! Each row is a distinct input along what the rule generalises over: which operation the token
//! was spent on, which parameter the replay differs in (a name, a launch parameter, a
//! description, a source version, the default version a modify names), and whether the token is
//! the same, another one or absent — so the one recorded replay is a row rather than the
//! specification.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use ec2::state::ComAmazonawsEc2Amazonec2State as Ec2State;

use super::ec2_query::{element, elements, error_code, error_message, owned};

/// The Region every call here is signed for. A launch template carries no Region member, so the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// An AMI id of the right FORM for the launch parameters every row carries: a launch template
/// stores its parameters without resolving them, so which image it names is not the subject.
const SOME_AMI: &str = "ami-00000000000000001";

/// The code EC2 refuses a reused client token carrying other parameters with, for every
/// operation that takes one.
const MISMATCH_CODE: &str = "IdempotentParameterMismatch";

/// The sentence EC2 words that refusal with for a launch-template CREATE, as the recorded
/// refusal of a replayed `CreateLaunchTemplateVersion` token words it.
const CREATE_MISMATCH_MESSAGE: &str = "Client token already used before";

/// The sentence EC2 words the same class with for `ModifyLaunchTemplate`, which is NOT the
/// creates' wording.
const MODIFY_MISMATCH_MESSAGE: &str = "The specified client token has already been used before.";

/// One ec2Query call through the shared harness.
async fn api(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `LaunchTemplateData.<member>` parameter.
fn data(member: &str, value: &str) -> (String, String) {
    p(&format!("LaunchTemplateData.{member}"), value)
}

/// One call that has to succeed, as the body it answered.
async fn ok(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = api(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// How many versions the store holds for `launch_template_id`, read off the store rather than
/// off a response: the rule is about what a refused or replayed request WROTE.
fn stored_versions(engine: &engine::InMemoryEngine, launch_template_id: &str) -> usize {
    engine
        .state::<Ec2State>()
        .lock()
        .launch_templates
        .get(launch_template_id)
        .map_or(0, |record| record.versions.len())
}

/// How many launch templates the store holds.
fn stored_templates(engine: &engine::InMemoryEngine) -> usize {
    engine.state::<Ec2State>().lock().launch_templates.len()
}

/// The `defaultVersionNumber` `DescribeLaunchTemplates` reports for one template — the read a
/// client resolves "which version do my instances launch from" through.
async fn described_default_version(
    case: &str,
    router: &MultiServiceRouter,
    launch_template_id: &str,
) -> String {
    let body = ok(
        case,
        router,
        "DescribeLaunchTemplates",
        &super::ec2_query::indexed("LaunchTemplateId", &[launch_template_id]),
    )
    .await;
    element(&body, "defaultVersionNumber").unwrap_or_else(|| {
        panic!("case {case:?}: the describe must report a defaultVersionNumber: {body}")
    })
}

/// A template named `name` holding two versions — version 1 `t3.micro`, version 2 `t3.small` —
/// created without any client token, so a row's token is the first one spent on it. Answers its
/// id.
async fn template_with_two_versions(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
) -> String {
    let body = ok(
        case,
        router,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            data("ImageId", SOME_AMI),
            data("InstanceType", "t3.micro"),
        ],
    )
    .await;
    let launch_template_id = element(&body, "launchTemplateId").unwrap_or_else(|| {
        panic!("case {case:?}: the create must report the id it minted: {body}")
    });
    ok(
        case,
        router,
        "CreateLaunchTemplateVersion",
        &[
            p("LaunchTemplateId", launch_template_id.clone()),
            data("InstanceType", "t3.small"),
            p("VersionDescription", "second small"),
        ],
    )
    .await;
    launch_template_id
}

/// Which operation a row spends its token on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spent {
    /// `CreateLaunchTemplate`: the row's parameters name the template to create.
    CreateTemplate,
    /// `CreateLaunchTemplateVersion` against a template the row set up.
    CreateVersion,
    /// `ModifyLaunchTemplate` against a template the row set up.
    Modify,
}

impl Spent {
    /// The action name this operation reaches the wire under.
    fn action(self) -> &'static str {
        match self {
            Spent::CreateTemplate => "CreateLaunchTemplate",
            Spent::CreateVersion => "CreateLaunchTemplateVersion",
            Spent::Modify => "ModifyLaunchTemplate",
        }
    }

    /// The sentence EC2 refuses a mismatched replay of it with.
    fn mismatch_message(self) -> &'static str {
        match self {
            Spent::CreateTemplate | Spent::CreateVersion => CREATE_MISMATCH_MESSAGE,
            Spent::Modify => MODIFY_MISMATCH_MESSAGE,
        }
    }
}

/// One replay row: the operation the token is spent on, the parameters of the first request and
/// the parameters the replay differs in.
struct ReplayRow {
    case: &'static str,
    spent: Spent,
    /// The parameters of the FIRST request, beside the template reference and the token.
    first: Vec<(String, String)>,
    /// The parameters of the SECOND request under the same token, which differ from `first`.
    second: Vec<(String, String)>,
}

/// The full parameter list for one call of a row: the template the row set up (for the two
/// operations that name one), the row's own parameters, and the token.
fn row_params(
    spent: Spent,
    launch_template_id: &str,
    token: &str,
    own: &[(String, String)],
) -> Vec<(String, String)> {
    let mut params = match spent {
        Spent::CreateTemplate => Vec::new(),
        Spent::CreateVersion | Spent::Modify => vec![p("LaunchTemplateId", launch_template_id)],
    };
    params.extend(own.iter().cloned());
    params.push(p("ClientToken", token));
    params
}

/// RULE 2: the same token with DIFFERENT parameters is refused 400 `IdempotentParameterMismatch`,
/// in the sentence that operation words it with, and nothing is written.
///
/// The rows differ along the operation the token was spent on and the parameter the replay
/// changes — a template name, a launch parameter, a version description, a source version, and
/// the version a modify makes default.
#[tokio::test]
async fn a_replayed_token_carrying_other_parameters_is_refused() {
    let rows: Vec<ReplayRow> = vec![
        ReplayRow {
            case: "CreateLaunchTemplate, another name",
            spent: Spent::CreateTemplate,
            first: vec![
                p("LaunchTemplateName", "token.create.name-one"),
                data("ImageId", SOME_AMI),
            ],
            second: vec![
                p("LaunchTemplateName", "token.create.name-two"),
                data("ImageId", SOME_AMI),
            ],
        },
        ReplayRow {
            case: "CreateLaunchTemplate, another launch parameter",
            spent: Spent::CreateTemplate,
            first: vec![
                p("LaunchTemplateName", "token.create.parameter"),
                data("ImageId", SOME_AMI),
                data("InstanceType", "t3.micro"),
            ],
            second: vec![
                p("LaunchTemplateName", "token.create.parameter"),
                data("ImageId", SOME_AMI),
                data("InstanceType", "t3.large"),
            ],
        },
        ReplayRow {
            case: "CreateLaunchTemplateVersion, another launch parameter",
            spent: Spent::CreateVersion,
            first: vec![data("InstanceType", "t3.medium")],
            second: vec![data("InstanceType", "t3.large")],
        },
        ReplayRow {
            case: "CreateLaunchTemplateVersion, another version description",
            spent: Spent::CreateVersion,
            first: vec![
                data("InstanceType", "t3.medium"),
                p("VersionDescription", "third medium"),
            ],
            second: vec![
                data("InstanceType", "t3.medium"),
                p("VersionDescription", "third, medium"),
            ],
        },
        ReplayRow {
            case: "CreateLaunchTemplateVersion, another source version",
            spent: Spent::CreateVersion,
            first: vec![
                p("SourceVersion", "1"),
                data("InstanceType", "t3.large"),
                p("VersionDescription", "from the first"),
            ],
            second: vec![
                p("SourceVersion", "2"),
                data("InstanceType", "t3.large"),
                p("VersionDescription", "from the first"),
            ],
        },
        ReplayRow {
            case: "ModifyLaunchTemplate, another default version",
            spent: Spent::Modify,
            first: vec![p("SetDefaultVersion", "2")],
            second: vec![p("SetDefaultVersion", "1")],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let launch_template_id =
            template_with_two_versions(case, &router, &format!("token.row-{index}")).await;
        let token = format!("token-{index:04}");

        ok(
            case,
            &router,
            row.spent.action(),
            &row_params(row.spent, &launch_template_id, &token, &row.first),
        )
        .await;
        let templates_after_the_first = stored_templates(&engine);
        let versions_after_the_first = stored_versions(&engine, &launch_template_id);
        let default_after_the_first =
            described_default_version(case, &router, &launch_template_id).await;

        let (status, body) = api(
            &router,
            row.spent.action(),
            &row_params(row.spent, &launch_template_id, &token, &row.second),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for the replay, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            MISMATCH_CODE,
            "case {case:?}: expected the code {MISMATCH_CODE}, got body {body}"
        );
        assert_eq!(
            error_message(&body),
            row.spent.mismatch_message(),
            "case {case:?}: expected the message {:?}, got body {body}",
            row.spent.mismatch_message()
        );
        assert_eq!(
            stored_templates(&engine),
            templates_after_the_first,
            "case {case:?}: a refused replay must store no template, expected \
             {templates_after_the_first} stored"
        );
        assert_eq!(
            stored_versions(&engine, &launch_template_id),
            versions_after_the_first,
            "case {case:?}: a refused replay must store no version, expected \
             {versions_after_the_first} stored"
        );
        let default_now = described_default_version(case, &router, &launch_template_id).await;
        assert_eq!(
            default_now, default_after_the_first,
            "case {case:?}: a refused replay must leave the default version where it was, \
             expected {default_after_the_first:?}, got {default_now:?}"
        );
    }
}

/// RULE 1: a repeat of the SAME request under the same token is answered with what the first one
/// answered, and acts no second time — read back through the describes.
#[tokio::test]
async fn a_repeated_request_under_one_token_is_answered_and_not_applied_again() {
    let case = "repeat";
    let (router, engine) = super::ec2_query::emulator();

    // The create: one token, two identical calls, one template.
    let create = vec![
        p("LaunchTemplateName", "token.repeat"),
        data("ImageId", SOME_AMI),
        data("InstanceType", "t3.micro"),
        p("ClientToken", "repeat-create"),
    ];
    let first = ok(case, &router, "CreateLaunchTemplate", &create).await;
    let launch_template_id = element(&first, "launchTemplateId").unwrap_or_default();
    let repeat = ok(case, &router, "CreateLaunchTemplate", &create).await;
    assert_eq!(
        element(&repeat, "launchTemplateId").unwrap_or_default(),
        launch_template_id,
        "case {case:?}: a repeated create answers with the template it created, got {repeat}"
    );
    assert_eq!(
        stored_templates(&engine),
        1,
        "case {case:?}: a repeated create stores no second template"
    );

    // The version create: one token, two identical calls, one version.
    let create_version = vec![
        p("LaunchTemplateId", launch_template_id.clone()),
        data("InstanceType", "t3.small"),
        p("ClientToken", "repeat-version"),
    ];
    let first = ok(case, &router, "CreateLaunchTemplateVersion", &create_version).await;
    let version_number = element(&first, "versionNumber").unwrap_or_default();
    let repeat = ok(case, &router, "CreateLaunchTemplateVersion", &create_version).await;
    assert_eq!(
        element(&repeat, "versionNumber").unwrap_or_default(),
        version_number,
        "case {case:?}: a repeated version create answers with the version it created, \
         got {repeat}"
    );
    assert_eq!(
        stored_versions(&engine, &launch_template_id),
        2,
        "case {case:?}: a repeated version create stores no second version"
    );

    // The modification: one token, two identical calls, the same default version — and the
    // versions the template holds are the two it had.
    let modify = vec![
        p("LaunchTemplateId", launch_template_id.clone()),
        p("SetDefaultVersion", "2"),
        p("ClientToken", "repeat-modify"),
    ];
    ok(case, &router, "ModifyLaunchTemplate", &modify).await;
    let repeat = ok(case, &router, "ModifyLaunchTemplate", &modify).await;
    assert_eq!(
        element(&repeat, "defaultVersionNumber").unwrap_or_default(),
        "2",
        "case {case:?}: a repeated modify answers with the default version it set, got {repeat}"
    );
    let described = described_default_version(case, &router, &launch_template_id).await;
    assert_eq!(
        described, "2",
        "case {case:?}: the stored default version must be the one the modify set, got \
         {described:?}"
    );
}

/// RULE 1, the half a modification has that a create does not: a replayed modification is
/// ANSWERED, not applied, so the default version another call has since set stays where that
/// call put it.
#[tokio::test]
async fn a_replayed_modification_does_not_move_a_default_version_another_call_set() {
    let case = "replayed modification";
    let (router, engine) = super::ec2_query::emulator();
    let launch_template_id = template_with_two_versions(case, &router, "token.modify").await;

    let modify_to_two = vec![
        p("LaunchTemplateId", launch_template_id.clone()),
        p("SetDefaultVersion", "2"),
        p("ClientToken", "modify-0001"),
    ];
    ok(case, &router, "ModifyLaunchTemplate", &modify_to_two).await;
    assert_eq!(
        described_default_version(case, &router, &launch_template_id).await,
        "2",
        "case {case:?}: the first modification must set the default version it names"
    );

    // Another request — another token — moves the default version back.
    ok(
        case,
        &router,
        "ModifyLaunchTemplate",
        &[
            p("LaunchTemplateId", launch_template_id.clone()),
            p("SetDefaultVersion", "1"),
            p("ClientToken", "modify-0002"),
        ],
    )
    .await;
    assert_eq!(
        described_default_version(case, &router, &launch_template_id).await,
        "1",
        "case {case:?}: a request of its own must be applied"
    );

    // The replay of the first token answers what that modification answered, and writes nothing.
    let replay = ok(case, &router, "ModifyLaunchTemplate", &modify_to_two).await;
    assert_eq!(
        element(&replay, "defaultVersionNumber").unwrap_or_default(),
        "2",
        "case {case:?}: a replay answers with what the first modification answered, got {replay}"
    );
    let described = described_default_version(case, &router, &launch_template_id).await;
    assert_eq!(
        described, "1",
        "case {case:?}: a replayed modification must leave the default version where the \
         later request put it, got {described:?}"
    );
    assert_eq!(
        stored_versions(&engine, &launch_template_id),
        2,
        "case {case:?}: a replayed modification must not change which versions are stored"
    );
}

/// RULE 3: a request carrying ANOTHER token, or none at all, is a request of its own — so it is
/// applied, and the version it stores is one more version the template holds.
#[tokio::test]
async fn another_token_or_no_token_at_all_is_a_request_of_its_own() {
    let case = "fresh token";
    let (router, engine) = super::ec2_query::emulator();
    let launch_template_id = template_with_two_versions(case, &router, "token.fresh").await;

    let version = |token: Option<&str>| {
        let mut params = vec![
            p("LaunchTemplateId", launch_template_id.clone()),
            data("InstanceType", "t3.large"),
        ];
        if let Some(token) = token {
            params.push(p("ClientToken", token));
        }
        params
    };

    let third = ok(
        case,
        &router,
        "CreateLaunchTemplateVersion",
        &version(Some("fresh-0001")),
    )
    .await;
    let fourth = ok(
        case,
        &router,
        "CreateLaunchTemplateVersion",
        &version(Some("fresh-0002")),
    )
    .await;
    assert_ne!(
        element(&third, "versionNumber").unwrap_or_default(),
        element(&fourth, "versionNumber").unwrap_or_default(),
        "case {case:?}: another token creates another version, got {fourth}"
    );

    // A request carrying no token names no earlier request, so two of them are two versions.
    ok(case, &router, "CreateLaunchTemplateVersion", &version(None)).await;
    ok(case, &router, "CreateLaunchTemplateVersion", &version(None)).await;
    assert_eq!(
        stored_versions(&engine, &launch_template_id),
        6,
        "case {case:?}: two tokened and two untokened creates store four versions beside the \
         two the template held"
    );

    // And every one of them is reported by the read, so the store and the reports agree.
    let body = ok(
        case,
        &router,
        "DescribeLaunchTemplateVersions",
        &[p("LaunchTemplateId", launch_template_id.clone())],
    )
    .await;
    let reported = elements(&body, "versionNumber");
    assert_eq!(
        reported,
        owned(&["6", "5", "4", "3", "2", "1"]),
        "case {case:?}: the read must report every stored version, newest first, got {body}"
    );
}
