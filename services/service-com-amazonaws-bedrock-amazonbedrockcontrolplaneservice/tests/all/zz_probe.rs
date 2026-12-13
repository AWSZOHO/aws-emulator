// SPDX-License-Identifier: CC0-1.0

//! A PROBE across the three reads of one published model, driven end to end over the same
//! `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **The reads of a published model agree about that one model**: the catalogue read reports
//! its published brand, the availability read reports its standing under the model's
//! unversioned id, and the agreement-offers read reports the terms that model is offered on —
//! all three off the same catalogue row, so a client that walks from the catalogue to the
//! availability to the offer stays on one model.
//!
//! The per-rule tables live in the suites that own each read
//! (`tests/all/published_model_brand.rs`, `tests/all/foundation_model_availability.rs`,
//! `tests/all/published_agreement_offer_terms.rs`); this is the one row that crosses them.

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, REGION};

#[tokio::test]
async fn the_three_reads_of_one_published_model_agree_about_it() {
    let emu = emulator();
    // A model offered under a provider's own terms — the class that has an offer at all —
    // whose id carries a version qualifier, so the availability read's identity rule is
    // exercised too. Read off the catalogue rather than written out.
    let model = bedrock::state::FOUNDATION_MODELS
        .iter()
        .find(|model| {
            bedrock::state::model_offered_under_agreement(model) && model.model_id.contains(':')
        })
        .expect("the catalog must carry a versioned model offered under an agreement");
    let case = model.model_id;

    let read = emu
        .call_in_region(
            REGION,
            "GET",
            &format!("/foundation-models/{}", label(model.model_id)),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case {case}: the catalogue read must answer 200, got {} {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.get("modelDetails")
            .get("modelName")
            .and_then(Value::as_str),
        Some(model.model_name),
        "case {case}: the read must report the row's published brand, got {:?}",
        read.body
    );

    let standing = emu
        .call_in_region(
            REGION,
            "GET",
            &format!("/foundation-model-availability/{}", label(model.model_id)),
            None,
        )
        .await;
    assert_eq!(
        standing.status, 200,
        "case {case}: the availability read must answer 200, got {} {:?}",
        standing.status, standing.body
    );
    assert_eq!(
        standing.text("modelId"),
        bedrock::state::unversioned_model_id(model.model_id),
        "case {case}: the standing must be reported under the model's unversioned id, got {:?}",
        standing.body
    );

    let listed = emu
        .call_in_region(
            REGION,
            "GET",
            &format!(
                "/list-foundation-model-agreement-offers/{}",
                label(model.model_id)
            ),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case}: the offers read must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    let offers = listed.get("offers").as_array().cloned().unwrap_or_default();
    let terms = offers
        .first()
        .map(|offer| offer["termDetails"].clone())
        .unwrap_or(Value::Null);
    assert!(
        terms["usageBasedPricingTerm"]["rateCard"]
            .as_array()
            .is_some_and(|rates| !rates.is_empty())
            && terms["legalTerm"]["url"].is_string()
            && terms["supportTerm"]["refundPolicyDescription"].is_string(),
        "case {case}: the offer must state the terms it is made on, got {terms:?}"
    );
}
