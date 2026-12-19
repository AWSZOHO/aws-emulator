// SPDX-License-Identifier: CC0-1.0

//! Which sentence an inline revision stating NEITHER member earns, per call.
//!
//! RULE under test: an inline revision that states neither its content nor its
//! digest is refused with HTTP 400 `InvalidRevisionException`, and CodeDeploy
//! words that refusal as what the call was going to do with the revision — only
//! the call whose purpose is REGISTERING one states the registering, so every
//! other call that takes a revision (the one that deploys it and the two that
//! read one back) states the revision's own fault, naming BOTH members of the
//! inline pair because either one alone would have satisfied the service.
//!
//! The pair is `AppSpecContent{content, sha256}` and, for the deprecated inline
//! form, `RawString{content, sha256}`
//! (`smithy_query(query="shape",shape="AppSpecContent")`,
//! `smithy_query(query="shape",shape="RawString")`), and
//! `InvalidRevisionException` is a client error at HTTP 400
//! (`smithy_query(query="operation",operation="CreateDeployment")`).
//!
//! The table's rows differ along what the rule generalises over: the operation
//! that read the revision, the inline FORM the pair came in, HOW the pair states
//! nothing (both members absent, an empty content, an empty content beside an
//! empty digest) and the compute platform the application runs on. The
//! last case is the other half of the sentence: a revision stating only its
//! DIGEST is a revision, so the deploying call takes it — which is what makes
//! "both" the truth the sentence tells.
//!
//! The sentences are spelled out here rather than read from the service, so a
//! later edit to the wording fails this suite instead of passing it. The harness
//! is the lifecycle suite's, so every case goes through the front door a client
//! uses.

use serde_json::{json, Value};

use super::codedeploy_lifecycle::{all_at_once_config, error_code, seeded_group, Emulator};

/// What the call that REGISTERS a revision states.
const REGISTERING: &str = "Content can not be empty when registering new revision";

/// What every other call taking a revision states.
const NOT_REGISTERING: &str = "Content and Sha256 value of the string can't both be empty";

/// A revision in `form` (`appSpecContent` or `string`) carrying exactly the
/// members the case states.
fn inline_revision(form: &str, content: Option<&str>, sha256: Option<&str>) -> Value {
    let mut inline = json!({});
    if let Some(content) = content {
        inline["content"] = json!(content);
    }
    if let Some(sha256) = sha256 {
        inline["sha256"] = json!(sha256);
    }
    let mut revision = json!({
        "revisionType": if form == "string" { "String" } else { "AppSpecContent" },
    });
    revision[form] = inline;
    revision
}

/// Call `operation`, require HTTP 400 `InvalidRevisionException`, and answer the
/// sentence it carried.
async fn refusal_sentence(emulator: &Emulator, case: &str, operation: &str, request: Value) -> String {
    let (status, body) = emulator.call(operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {operation}, got {status} with {body:?}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "InvalidRevisionException",
        "case {case:?}: expected InvalidRevisionException from {operation}, got {code} with \
         {body:?}"
    );
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: expected a string $.message, got {body}"))
        .to_string()
}

#[tokio::test]
async fn only_the_registering_call_words_the_empty_inline_revision_refusal_as_registering() {
    let emulator = Emulator::new();

    // The compute platform is one of the dimensions: the same revision earns the
    // same sentence whichever platform the application it was sent to runs on.
    for platform in ["Server", "Lambda"] {
        let application = format!("empty-inline-{platform}");
        let group = seeded_group(&emulator, &application, platform).await;

        // How the pair states nothing, in each inline form the model holds.
        let empty: &[(&str, Value)] = &[
            (
                "an appSpecContent stating neither member",
                inline_revision("appSpecContent", None, None),
            ),
            (
                "an appSpecContent whose content is empty",
                inline_revision("appSpecContent", Some(""), None),
            ),
            (
                "an appSpecContent whose content and digest are both empty",
                inline_revision("appSpecContent", Some(""), Some("")),
            ),
            (
                "a string revision stating neither member",
                inline_revision("string", None, None),
            ),
            (
                "a string revision whose content and digest are both empty",
                inline_revision("string", Some(""), Some("")),
            ),
            (
                "a string revision whose content is empty",
                inline_revision("string", Some(""), None),
            ),
        ];

        for (row, revision) in empty {
            let mut create = json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": revision,
            });
            if let Some(config) = all_at_once_config(platform) {
                create["deploymentConfigName"] = json!(config);
            }
            // And the operation that read it: the one that deploys the revision,
            // the one that registers it, and the two that read one back.
            let calls: &[(&str, Value, &str)] = &[
                ("CreateDeployment", create, NOT_REGISTERING),
                (
                    "RegisterApplicationRevision",
                    json!({"applicationName": application, "revision": revision}),
                    REGISTERING,
                ),
                (
                    "GetApplicationRevision",
                    json!({"applicationName": application, "revision": revision}),
                    NOT_REGISTERING,
                ),
                (
                    "BatchGetApplicationRevisions",
                    json!({"applicationName": application, "revisions": [revision]}),
                    NOT_REGISTERING,
                ),
            ];
            for (operation, request, expected) in calls {
                let case = format!("{row} on {operation} of a {platform} application");
                let answered = refusal_sentence(&emulator, &case, operation, request.clone()).await;
                assert_eq!(
                    answered, *expected,
                    "case {case:?}: expected {expected:?}, got {answered:?}"
                );
            }
        }

        // The other half of the sentence: stating only the DIGEST satisfies the
        // service, so the call that deploys a revision takes one — "both" is not
        // a figure of speech.
        let case = format!("an appSpecContent stating only its digest on a {platform} application");
        let digest_only = inline_revision(
            "appSpecContent",
            None,
            Some("4355a46b19d348dc2f57c046f8ef63d4538ebb936000f3c9ee954a27460dd865"),
        );
        let mut create = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "revision": digest_only,
        });
        if let Some(config) = all_at_once_config(platform) {
            create["deploymentConfigName"] = json!(config);
        }
        let (status, body) = emulator.call("CreateDeployment", create).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the deployment to be created, got {status} with {body:?}"
        );
        assert!(
            body["deploymentId"]
                .as_str()
                .is_some_and(|id| id.starts_with("d-")),
            "case {case:?}: expected a minted deploymentId, got {body:?}"
        );
    }
}
