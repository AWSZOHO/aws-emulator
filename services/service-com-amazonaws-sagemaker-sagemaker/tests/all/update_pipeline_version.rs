// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdatePipelineVersion`: the members ONE version of a
//! pipeline carries — its display name, its description and the aliases assigned to it —
//! and what every reader of that version then reports.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `inference_deployment_lifecycle` declares.
//!
//! The RULES under test, each asserted over a TABLE of inputs rather than one call:
//!
//! * a version RETAINS what a call set on it — display name, description and aliases —
//!   and every reader of that version (the pipeline's describe and the version listing)
//!   reports those members, while a member the call left out keeps the value the version
//!   held and a version no call has named keeps the default display name its id gives it;
//! * an alias names ONE version of a pipeline: adding an alias another version holds is
//!   refused, and removing it from that version first is what moves it, so the alias
//!   resolves to the version it was last added to;
//! * a pipeline or a version id the account does not hold, an alias named in both lists,
//!   and an update that would leave a version holding more aliases than one version may
//!   hold are each refused and change nothing.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state;

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use crate::pipeline_lifecycle::{create_body, definition, step, token};

/// The display name a version no call has named is shown under: the letter `V` and the
/// version's own id. Spelled out here rather than imported from the crate, so the default
/// itself is under test.
fn default_display_name(version: i64) -> String {
    format!("V{version}")
}

/// What AWS answers an addition of an alias another version of the same pipeline holds
/// with — the fixed text of the `ConflictException` that refusal carries, with the alias
/// the request named filled in.
fn alias_already_assigned(alias: &str) -> String {
    format!(
        "Alias '{alias}' is already assigned to a different version. Remove it from the other \
         version first."
    )
}

/// The ARN a pipeline created in this suite's Region carries.
fn pipeline_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:pipeline/{name}")
}

/// The members one version of `name` carries, as a reader reports them: the display name,
/// the description and the aliases.
type VersionMembers = (Option<String>, Option<String>, Option<Vec<String>>);

/// Read `summary`'s version-identifying members.
fn members_of(summary: &Value) -> VersionMembers {
    let text = |member: &str| {
        summary
            .get(member)
            .and_then(Value::as_str)
            .map(ToString::to_string)
    };
    (
        text("PipelineVersionDisplayName"),
        text("PipelineVersionDescription"),
        summary
            .get("PipelineVersionAliases")
            .and_then(Value::as_array)
            .map(|aliases| {
                aliases
                    .iter()
                    .map(|alias| alias.as_str().unwrap_or_default().to_string())
                    .collect()
            }),
    )
}

/// The members `ListPipelineVersions` reports for the version `version` of `name`.
async fn listed_members(emulator: &Emulator, name: &str, version: i64) -> VersionMembers {
    let listing = emulator
        .ok("ListPipelineVersions", &json!({ "PipelineName": name }))
        .await;
    let summary = listing
        .get("PipelineVersionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("a PipelineVersionSummaries list, got {listing}"))
        .iter()
        .find(|summary| summary.get("PipelineVersionId").and_then(Value::as_i64) == Some(version))
        .unwrap_or_else(|| panic!("a summary for version {version}, got {listing}"))
        .clone();
    members_of(&summary)
}

/// The members `DescribePipeline` reports for the version `version` of `name`.
async fn described_members(emulator: &Emulator, name: &str, version: i64) -> VersionMembers {
    let described = emulator
        .ok(
            "DescribePipeline",
            &json!({ "PipelineName": name, "PipelineVersionId": version }),
        )
        .await;
    members_of(&described)
}

/// Register `name` carrying one step and mint `extra_versions` further versions of it,
/// answering the pipeline's ARN.
async fn given_pipeline(emulator: &Emulator, name: &str, extra_versions: usize) -> String {
    let created = emulator
        .ok(
            "CreatePipeline",
            &create_body(
                name,
                &definition(json!([step("First", &[])])),
                &token(&format!("create{name}")),
            ),
        )
        .await;
    for index in 0..extra_versions {
        emulator
            .ok(
                "UpdatePipeline",
                &json!({
                    "PipelineName": name,
                    "PipelineDefinition": definition(json!([step(&format!("Step{index}"), &[])])),
                }),
            )
            .await;
    }
    str_field(&created, "PipelineArn")
}

/// `UpdatePipelineVersion` for version `version` of the pipeline at `arn`, with `extra`'s
/// members laid over the body.
async fn update(emulator: &Emulator, arn: &str, version: i64, extra: Value) -> (u16, Value) {
    let mut body = json!({ "PipelineArn": arn, "PipelineVersionId": version });
    for (member, value) in extra.as_object().expect("a JSON object of extra members") {
        body[member.as_str()] = value.clone();
    }
    emulator.call("UpdatePipelineVersion", &body).await
}

/// RULE: a pipeline version retains the display name, description and aliases a call set
/// on it, and every reader of that version reports them; a member the call left out keeps
/// the value the version held, and a version no call has named keeps the default display
/// name its id gives it.
#[tokio::test]
async fn a_version_retains_and_reports_what_an_update_set_on_it() {
    let emulator = Emulator::new();
    let name = "verupdate";
    // Three versions: the one the cases update, and one on each side of it so the update
    // is seen to touch exactly the version it named.
    let arn = given_pipeline(&emulator, name, 2).await;

    // Rows differ along which members the call supplies, whether a supplied member
    // replaces one already set, the ALIAS operation shape (add, remove, both at once, an
    // addition the version already holds) and the empty description the member admits
    // (`PipelineVersionDescription`, @length 0..3072).
    type Row = (&'static str, Value, VersionMembers);
    let rows: Vec<Row> = vec![
        (
            "display-name-only",
            json!({ "PipelineVersionDisplayName": "Candidate" }),
            (Some("Candidate".into()), None, None),
        ),
        (
            "description-only-keeps-the-display-name",
            json!({ "PipelineVersionDescription": "the candidate build" }),
            (
                Some("Candidate".into()),
                Some("the candidate build".into()),
                None,
            ),
        ),
        (
            "aliases-added",
            json!({ "PipelineVersionAliasOperations": { "Add": ["approved", "beta"] } }),
            (
                Some("Candidate".into()),
                Some("the candidate build".into()),
                Some(vec!["approved".into(), "beta".into()]),
            ),
        ),
        (
            "an-alias-the-version-already-holds-is-not-held-twice",
            json!({ "PipelineVersionAliasOperations": { "Add": ["approved"] } }),
            (
                Some("Candidate".into()),
                Some("the candidate build".into()),
                Some(vec!["approved".into(), "beta".into()]),
            ),
        ),
        (
            "one-alias-removed",
            json!({ "PipelineVersionAliasOperations": { "Remove": ["beta"] } }),
            (
                Some("Candidate".into()),
                Some("the candidate build".into()),
                Some(vec!["approved".into()]),
            ),
        ),
        (
            "added-and-removed-in-one-call",
            json!({
                "PipelineVersionAliasOperations": {
                    "Add": ["released"],
                    "Remove": ["approved"],
                },
            }),
            (
                Some("Candidate".into()),
                Some("the candidate build".into()),
                Some(vec!["released".into()]),
            ),
        ),
        (
            "renamed-and-redescribed",
            json!({
                "PipelineVersionDisplayName": "Shipped",
                "PipelineVersionDescription": "",
            }),
            (
                Some("Shipped".into()),
                Some(String::new()),
                Some(vec!["released".into()]),
            ),
        ),
        (
            "no-member-at-all-changes-nothing",
            json!({}),
            (
                Some("Shipped".into()),
                Some(String::new()),
                Some(vec!["released".into()]),
            ),
        ),
        (
            "every-alias-removed-leaves-none-to-report",
            json!({ "PipelineVersionAliasOperations": { "Remove": ["released"] } }),
            (Some("Shipped".into()), Some(String::new()), None),
        ),
    ];
    for (case, extra, expected) in rows {
        let (status, answered) = update(&emulator, &arn, 2, extra).await;
        assert_eq!(
            (
                status,
                answered.get("PipelineArn").and_then(Value::as_str),
                answered.get("PipelineVersionId").and_then(Value::as_i64),
            ),
            (200, Some(arn.as_str()), Some(2)),
            "case {case}: the update answers the pipeline and version it changed, got \
             {status} {answered:?}"
        );
        assert_eq!(
            listed_members(&emulator, name, 2).await,
            expected,
            "case {case}: the version listing reports what the version now holds"
        );
        assert_eq!(
            described_members(&emulator, name, 2).await,
            expected,
            "case {case}: the pipeline's describe reports the same members for that version"
        );
        // The versions on each side of it are untouched: each is still shown under the
        // default display name its own id gives it, with no description and no alias.
        for untouched in [1, 3] {
            assert_eq!(
                listed_members(&emulator, name, untouched).await,
                (Some(default_display_name(untouched)), None, None),
                "case {case}: version {untouched} is not what the update named"
            );
        }
    }
}

/// RULE: an alias names ONE version of a pipeline — an addition of an alias another
/// version of the same pipeline holds is refused with the modelled `ConflictException` and
/// changes nothing, and removing it from that version first is what moves it, so every
/// reader resolves the alias to the version it was last added to.
#[tokio::test]
async fn an_alias_names_one_version_and_moves_only_by_being_removed_first() {
    let emulator = Emulator::new();
    let name = "veralias";
    let arn = given_pipeline(&emulator, name, 1).await;

    // The alias starts on the pipeline's first version.
    let (status, _) = update(
        &emulator,
        &arn,
        1,
        json!({ "PipelineVersionAliasOperations": { "Add": ["approved"] } }),
    )
    .await;
    assert_eq!(status, 200, "the first version takes the alias");

    // Rows differ along which version an addition names while another version holds the
    // alias: the other version of the same pipeline, and the holder itself (which holds it
    // already, so there is nothing to take).
    for (case, version, expected_status) in [
        ("the-other-version", 2_i64, 400_u16),
        ("the-version-already-holding-it", 1, 200),
    ] {
        let (status, body) = update(
            &emulator,
            &arn,
            version,
            json!({ "PipelineVersionAliasOperations": { "Add": ["approved"] } }),
        )
        .await;
        assert_eq!(
            status, expected_status,
            "case {case}: an alias one version holds is not taken by another, got \
             {status} {body:?}"
        );
        if expected_status == 400 {
            assert_eq!(
                (error_code(&body).as_str(), message(&body).as_str()),
                ("ConflictException", alias_already_assigned("approved").as_str()),
                "case {case}: the refusal names the alias and what to do about it, got {body:?}"
            );
        }
    }
    // The refused addition changed nothing: the alias is still on the version that held it.
    assert_eq!(
        listed_members(&emulator, name, 1).await.2,
        Some(vec!["approved".to_string()]),
        "the version that held the alias still holds it after the refusal"
    );
    assert_eq!(
        listed_members(&emulator, name, 2).await.2,
        None,
        "the version the refused addition named took no alias"
    );

    // Removing it from the holder first is what moves it, and both readers then resolve
    // the alias to the version it was added to.
    let (status, _) = update(
        &emulator,
        &arn,
        1,
        json!({ "PipelineVersionAliasOperations": { "Remove": ["approved"] } }),
    )
    .await;
    assert_eq!(status, 200, "the holder releases the alias");
    let (status, _) = update(
        &emulator,
        &arn,
        2,
        json!({ "PipelineVersionAliasOperations": { "Add": ["approved"] } }),
    )
    .await;
    assert_eq!(status, 200, "the released alias is taken by the other version");
    assert_eq!(
        (
            listed_members(&emulator, name, 1).await.2,
            listed_members(&emulator, name, 2).await.2,
        ),
        (None, Some(vec!["approved".to_string()])),
        "the alias is assigned to exactly the version it was last added to"
    );
    // A describe naming the alias reads the version now holding it, which is how a client
    // confirms the move landed: the describe answers no version id, so the version it read
    // is told by the display name and the aliases it reports.
    let by_alias = emulator
        .ok(
            "DescribePipeline",
            &json!({ "PipelineName": name, "PipelineVersionAlias": "approved" }),
        )
        .await;
    assert_eq!(
        members_of(&by_alias),
        (
            Some(default_display_name(2)),
            None,
            Some(vec!["approved".to_string()])
        ),
        "the alias resolves to the version it was moved to, got {by_alias}"
    );
}

/// RULE: an update that names a pipeline or a version the account does not hold, names one
/// alias in both lists, or would leave a version holding more aliases than one version may
/// hold is refused, and the version keeps exactly what it held.
#[tokio::test]
async fn an_update_that_cannot_be_applied_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let name = "verrefusal";
    let arn = given_pipeline(&emulator, name, 0).await;
    emulator
        .ok(
            "UpdatePipelineVersion",
            &json!({
                "PipelineArn": arn,
                "PipelineVersionId": 1,
                "PipelineVersionDisplayName": "Kept",
                "PipelineVersionAliasOperations": { "Add": ["kept"] },
            }),
        )
        .await;

    // Rows differ along WHY the update cannot be applied: the pipeline, the version, the
    // two alias lists disagreeing, and the bound on how many aliases one version may hold.
    let too_many: Vec<String> = (0..state::PIPELINE_VERSION_ALIASES_PER_VERSION)
        .map(|index| format!("alias-{index}"))
        .collect();
    let rows: Vec<(&str, String, i64, Value, &str, String)> = vec![
        (
            "a-pipeline-nothing-holds",
            pipeline_arn("nosuchpipeline"),
            1,
            json!({ "PipelineVersionDisplayName": "Named" }),
            "ResourceNotFound",
            state::does_not_exist(state::PIPELINE_ENTITY, &pipeline_arn("nosuchpipeline")),
        ),
        (
            "a-version-the-pipeline-does-not-hold",
            arn.clone(),
            7,
            json!({ "PipelineVersionDisplayName": "Named" }),
            "ResourceNotFound",
            state::pipeline_version_id_not_found(&arn, 7),
        ),
        (
            "one-alias-in-both-lists",
            arn.clone(),
            1,
            json!({
                "PipelineVersionAliasOperations": {
                    "Add": ["ambiguous"],
                    "Remove": ["ambiguous"],
                },
            }),
            "ValidationException",
            state::pipeline_version_alias_in_both_lists("ambiguous"),
        ),
        (
            "more-aliases-than-one-version-may-hold",
            arn.clone(),
            1,
            json!({ "PipelineVersionAliasOperations": { "Add": too_many } }),
            "ValidationException",
            state::pipeline_version_alias_limit_exceeded(
                state::PIPELINE_VERSION_ALIASES_PER_VERSION + 1,
            ),
        ),
    ];
    for (case, named, version, extra, code, expected_message) in rows {
        let (status, body) = update(&emulator, &named, version, extra).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, code, expected_message.as_str()),
            "case {case}: the update is refused in the service's words for it, got \
             {status} {body:?}"
        );
    }

    // Every refusal above left the version exactly as the one accepted update left it.
    assert_eq!(
        listed_members(&emulator, name, 1).await,
        (
            Some("Kept".to_string()),
            None,
            Some(vec!["kept".to_string()])
        ),
        "a refused update writes nothing to the version it named"
    );
}
