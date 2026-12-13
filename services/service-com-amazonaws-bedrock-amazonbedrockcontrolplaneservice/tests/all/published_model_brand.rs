// SPDX-License-Identifier: CC0-1.0

//! The BRAND a published catalog row carries, read back through both readers of that row
//! over the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **A catalog row reports the display name AWS publishes for that model** — branded data
//! carried for the model, like the family line and the publication date beside it — **and not
//! a name rendered from the model id**. The id names the model on the wire; the brand is what
//! a client shows in a model picker and sometimes matches against, so the two are different
//! facts and neither is computable from the other.
//!
//! `modelName` targets `BrandedName` (`smithy_query(query="shape",shape="BrandedName")`),
//! whose `@length` max of twenty characters AWS's own published catalog exceeds for some rows;
//! a response member carries the published brand, and the constraint is inert there because
//! the validating walk runs on operation INPUTS.
//!
//! # What the table generalises over
//!
//! The rows are the catalog rows whose published brand is on record, each asserted through
//! BOTH readers of the row — `GetFoundationModel` and `ListFoundationModels` — so the brand
//! is one published value rather than one reader's rendering, and each asserted to differ
//! from the name its own id renders to ([`id_rendering`]), which is the defect this pins.

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, Emulator, REGION};

/// The published catalog this service serves.
const CATALOG: &[bedrock::state::FoundationModel] = bedrock::state::FOUNDATION_MODELS;

/// The rows whose published display name is on record: the model id, and the brand AWS
/// publishes for it (recorded behaviour — the model states no brand for any model).
const PUBLISHED_BRANDS: &[(&str, &str)] = &[(
    "amazon.titan-embed-text-v2:0",
    "Titan Text Embeddings V2",
)];

/// The name a model id RENDERS to: the id without its provider prefix and without its
/// `:`-separated qualifiers, each `-`-separated word capitalised.
///
/// Not a rule of the service — the opposite: it is the mechanical rendering a brand must not
/// be, written here so a row can be held to differing from it.
fn id_rendering(model_id: &str) -> String {
    let without_qualifiers = model_id.split(':').next().unwrap_or(model_id);
    let after_provider = without_qualifiers
        .split_once('.')
        .map_or(without_qualifiers, |(_, rest)| rest);
    after_provider
        .split('-')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), characters.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// The `modelName` `GetFoundationModel` reports for `model_id`.
async fn read_brand(emulator: &Emulator, model_id: &str) -> String {
    let reply = emulator
        .call(
            "GET",
            &format!("/foundation-models/{}", label(model_id)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {model_id:?}: a catalogued model must be answered 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("modelDetails")
        .get("modelName")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `modelName` the listing reports for every model, keyed by `modelId`.
async fn listed_brands(emulator: &Emulator) -> Vec<(String, String)> {
    let reply = emulator
        .call_in_region(REGION, "GET", "/foundation-models", None)
        .await;
    assert_eq!(
        reply.status, 200,
        "the catalog must be served, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("modelSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| {
            (
                summary
                    .get("modelId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                summary
                    .get("modelName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_recorded_brand_is_reported_by_both_readers_and_is_not_rendered_from_the_id() {
    let emulator = emulator();
    let listed = listed_brands(&emulator).await;
    for (model_id, brand) in PUBLISHED_BRANDS {
        let case = *model_id;
        let row = CATALOG
            .iter()
            .find(|model| model.model_id == *model_id)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must carry this row"));
        assert_eq!(
            row.model_name, *brand,
            "case {case:?}: the row must carry the published brand, got {:?}",
            row.model_name
        );
        assert_eq!(
            read_brand(&emulator, model_id).await,
            *brand,
            "case {case:?}: the read of the model must report its published brand"
        );
        let in_listing = listed
            .iter()
            .find(|(listed_id, _)| listed_id == model_id)
            .map(|(_, listed_brand)| listed_brand.clone())
            .unwrap_or_default();
        assert_eq!(
            in_listing, *brand,
            "case {case:?}: the listing must report the same published brand, got \
             {in_listing:?}"
        );
        assert_ne!(
            *brand,
            id_rendering(model_id),
            "case {case:?}: the published brand must not be the name the id renders to"
        );
    }
}

#[tokio::test]
async fn every_row_is_branded_and_the_two_readers_agree() {
    let emulator = emulator();
    let listed = listed_brands(&emulator).await;
    for model in CATALOG {
        let case = model.model_id;
        assert!(
            !model.model_name.is_empty(),
            "case {case:?}: every published row carries a brand"
        );
        let in_listing = listed
            .iter()
            .find(|(listed_id, _)| listed_id == case)
            .map(|(_, brand)| brand.clone())
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report this row"));
        assert_eq!(
            in_listing, model.model_name,
            "case {case:?}: the listing must report the row's own brand, got {in_listing:?}"
        );
    }
}
