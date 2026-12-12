// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the refusal a read that addresses a lens AT A VERSION gets
//! when the lens carries no version of that name.
//!
//! The rule pinned here, over a TABLE of lenses, version spellings and operations rather
//! than one recorded request: such a read is a 404 `ResourceNotFoundException` naming the
//! LENS resource type, carrying the lens AS THE REQUEST SPELLED IT in `ResourceId`, and
//! stating the lens and the version it asked for and nothing else — neither the account the
//! lookup ran in nor the resource-type token — in `Message`:
//!
//! ```text
//! [ResourceNotFound] Lens <lens as sent> with version <version as sent> does not exist
//! ```
//!
//! Every surface that takes a `LensVersion` words it through the one builder
//! (`state::lens_version_not_found`): `GetLens`'s `LensVersion`,
//! `GetLensVersionDifference`'s `BaseLensVersion` and `TargetLensVersion`, and
//! `ExportLens`'s `LensVersion` — the last of which only ever names a CUSTOM lens, whose
//! import-and-publish chain `super::custom_lens_versions` drives, so it is not re-driven
//! here.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client is the shared `super::workload_harness`, and the two wire
//! helpers are the ones `super::get_lens` and `super::lens_version_difference` already
//! spell.

use serde_json::Value;

use super::get_lens::get_lens;
use super::lens_version_difference::difference;
use super::workload_harness::{official_lens_arn, Answer, Client};

/// Two AWS-official lenses whose content this emulator ships, so each HAS exactly one
/// published version and a request naming any other version of it names a version that
/// does not exist.
const FRAMEWORK_LENS: &str = "wellarchitected";
const SPECIALISED_LENS: &str = "serverless";

/// The version the named lens IS published at, read off the lens itself rather than
/// restated here, so a row built from it stays a version the lens does not carry however
/// this emulator's catalog is revised.
async fn published_version(client: &Client, alias: &str) -> String {
    let answer = get_lens(client, alias, None).await;
    assert_eq!(
        answer.status, 200,
        "case {alias:?}: the lens under test must be readable, got {answer:?}"
    );
    answer
        .body
        .get("Lens")
        .and_then(|lens| lens.get("LensVersion"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {alias:?}: the lens must report a version, got {answer:?}"))
        .to_string()
}

/// Every assertion the refusal of a version the lens does not carry owes.
fn assert_version_not_found(case: &str, answer: &Answer, alias: &str, version: &str) {
    assert_eq!(
        (answer.status, answer.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: a version the lens does not carry must be a 404 \
         ResourceNotFoundException, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("ResourceType").and_then(Value::as_str),
        Some("LENS"),
        "case {case:?}: the refusal must name the LENS resource type, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("ResourceId").and_then(Value::as_str),
        Some(alias),
        "case {case:?}: ResourceId must be the lens as sent, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("Message").and_then(Value::as_str),
        Some(
            format!("[ResourceNotFound] Lens {alias} with version {version} does not exist")
                .as_str()
        ),
        "case {case:?}: unexpected Message, got {answer:?}"
    );
}

/// The rule, over every lens spelling, every version spelling and every member that carries
/// a version.
///
/// Rows differ along the lens (two lenses, each named by its bare alias and by its ARN), the
/// shape of the version asked for (a number, the lens's own version extended, a word, one
/// character, and the longest value the modelled `@length(1, 32)` admits) and which member
/// carried it (`GetLens`'s `LensVersion`, and each side of the difference).
#[tokio::test]
async fn a_version_the_lens_does_not_carry_states_the_lens_and_the_version() {
    let client = Client::new();

    for lens in [FRAMEWORK_LENS, SPECIALISED_LENS] {
        let published = published_version(&client, lens).await;
        // The spellings a caller may name one lens by: the bare alias and the ARN form the
        // `LensAlias` doc shows. The refusal quotes whichever arrived, so both are rows.
        for (spelling, alias) in [
            ("bare-alias", lens.to_string()),
            ("official-arn", official_lens_arn("us-east-1", lens)),
        ] {
            for (shape, version) in [
                ("a-version-number", "0.1".to_string()),
                ("the-published-version-extended", format!("{published}.1")),
                ("a-word", "DRAFT".to_string()),
                ("one-character", "9".to_string()),
                // `LensVersion` is `@length(min: 1, max: 32)`, so 32 characters is the
                // longest value that reaches the handler at all.
                ("thirty-two-characters", "9".repeat(32)),
            ] {
                for (member, answer) in [
                    (
                        "GetLens/LensVersion",
                        get_lens(&client, &alias, Some(&version)).await,
                    ),
                    (
                        "GetLensVersionDifference/BaseLensVersion",
                        difference(&client, &alias, Some(&version), None).await,
                    ),
                    (
                        "GetLensVersionDifference/TargetLensVersion",
                        difference(&client, &alias, None, Some(&version)).await,
                    ),
                ] {
                    assert_version_not_found(
                        &format!("{lens}/{spelling}/{shape}/{member}"),
                        &answer,
                        &alias,
                        &version,
                    );
                }
            }

            // The version the lens IS at still resolves through both members, so every
            // refusal above is the version it names rather than a broken read.
            let present = get_lens(&client, &alias, Some(&published)).await;
            assert_eq!(
                present.status, 200,
                "case {lens}/{spelling}/\"published\": the version the lens carries must \
                 resolve, got {present:?}"
            );
            let compared = difference(&client, &alias, Some(&published), Some(&published)).await;
            assert_eq!(
                compared.status, 200,
                "case {lens}/{spelling}/\"published-difference\": the version the lens \
                 carries must compare, got {compared:?}"
            );
        }
    }
}
