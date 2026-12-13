// SPDX-License-Identifier: CC0-1.0

//! The TERMS `ListFoundationModelAgreementOffers` publishes for an offer, end to end over
//! the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **An offer states the terms it is made on**: its usage-based pricing term prices EVERY
//! dimension the model's usage is metered on — which is decided by what the model produces —
//! each row naming that dimension, the unit its price is published per, the price of one such
//! unit and a description of the rate; its legal term names the licence document the
//! acceptance binds the account to; and its support term states the refund policy of those
//! charges. None of the three is reported as an empty structure, because a caller reads them
//! BEFORE accepting an agreement and a client that indexes the first row of the rate card
//! finds a row there.
//!
//! `TermDetails` requires all three structures and leaves `validityTerm` optional
//! (`smithy_query(query="shape",shape="TermDetails")`), and every member of
//! `DimensionalPriceRate`, `LegalTerm` and `SupportTerm` is optional
//! (`query="shape"` on each), so WHICH of them an offer fills is the rule above rather than
//! the model's requiredness.
//!
//! # What the table generalises over
//!
//! The rows are EVERY model of the published catalog that is offered under a provider's own
//! terms, so they span every third-party provider in it and every output class the catalog
//! carries — a model that answers a written turn, one that answers a spoken one, one that
//! answers with an embedding vector, one that generates an image and one that generates a
//! clip — and the expected dimension SET of each row is computed here from that row's own
//! published modalities rather than read back off the response.

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::foundation_model_agreement_offers::{offers, reported};
use crate::support::{emulator, Emulator};

/// The published catalog this service serves.
const CATALOG: &[bedrock::state::FoundationModel] = bedrock::state::FOUNDATION_MODELS;

/// `ModelModality` — the modality a WRITTEN turn of a conversation is made of
/// (`smithy_query(query="shape",shape="ModelModality")`).
const MODALITY_TEXT: &str = "TEXT";

/// The modality a SPOKEN turn is made of, which the catalog publishes for a speech-to-speech
/// model (recorded behaviour: the enum in this model copy declares no value for it).
const MODALITY_SPEECH: &str = "SPEECH";

/// `ModelModality` — the modality of a generated image.
const MODALITY_IMAGE: &str = "IMAGE";

/// The modality of a generated clip, published for the rows that generate one (recorded
/// behaviour, like [`MODALITY_SPEECH`]).
const MODALITY_VIDEO: &str = "VIDEO";

/// The dimensions this model's usage must be priced on, in the order a rate card reports
/// them: what the model is PROMPTED with is always metered, and what it PRODUCES decides the
/// rest — tokens for a model that answers a turn, images for one that generates an image,
/// seconds for one that generates a clip.
///
/// Computed here from the row's published modalities, so the assertion is this rule and not
/// the service's own rendering of it.
fn expected_dimensions(model: &bedrock::state::FoundationModel) -> Vec<&'static str> {
    let mut expected = vec![bedrock::state::OFFER_DIMENSION_INPUT_TOKENS];
    if model.output_modalities.contains(&MODALITY_TEXT)
        || model.output_modalities.contains(&MODALITY_SPEECH)
    {
        expected.push(bedrock::state::OFFER_DIMENSION_OUTPUT_TOKENS);
    }
    if model.output_modalities.contains(&MODALITY_IMAGE) {
        expected.push(bedrock::state::OFFER_DIMENSION_IMAGES);
    }
    if model.output_modalities.contains(&MODALITY_VIDEO) {
        expected.push(bedrock::state::OFFER_DIMENSION_VIDEO_SECONDS);
    }
    expected
}

/// The string member `name` of `value`, or the empty string when it carries none.
fn text(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The one offer the catalog publishes for `model_id`, read over HTTP.
async fn only_offer(emulator: &Emulator, case: &str, model_id: &str) -> Value {
    let reply = offers(emulator, model_id, None).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: a model offered under a provider's terms must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let listed = reported(&reply);
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: the catalog publishes one offer per agreement-bearing model, got {:?}",
        reply.body
    );
    listed.into_iter().next().expect("one offer")
}

#[tokio::test]
async fn an_offer_prices_every_dimension_its_models_usage_is_metered_on() {
    let emulator = emulator();
    let mut priced = 0usize;
    for model in CATALOG {
        if !bedrock::state::model_offered_under_agreement(model) {
            continue;
        }
        let case = model.model_id;
        let offer = only_offer(&emulator, case, model.model_id).await;
        let terms = offer.get("termDetails").cloned().unwrap_or(Value::Null);
        let rate_card = terms["usageBasedPricingTerm"]
            .get("rateCard")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let dimensions: Vec<String> = rate_card.iter().map(|rate| text(rate, "dimension")).collect();
        assert_eq!(
            dimensions,
            expected_dimensions(model),
            "case {case:?}: the rate card must price the dimensions this model's usage is \
             metered on, got {rate_card:?}"
        );
        for rate in &rate_card {
            let (dimension, price, unit, description) = (
                text(rate, "dimension"),
                text(rate, "price"),
                text(rate, "unit"),
                text(rate, "description"),
            );
            // A price a caller can read as money: a positive decimal amount.
            let amount: f64 = price.parse().unwrap_or(-1.0);
            assert!(
                amount > 0.0,
                "case {case:?}: the {dimension} price must be a positive amount, got {price:?}"
            );
            assert!(
                !unit.is_empty(),
                "case {case:?}: the {dimension} rate must name the unit its price is per, got \
                 {rate:?}"
            );
            // The description reads the row back: the price, its unit and what is metered.
            assert!(
                description.contains(&price)
                    && description.contains(&unit)
                    && description.contains(&dimension),
                "case {case:?}: the {dimension} rate's description must state the rate it \
                 describes, got {description:?}"
            );
        }

        let legal = text(&terms["legalTerm"], "url");
        assert!(
            legal.starts_with("https://"),
            "case {case:?}: the legal term must name the licence document the acceptance binds \
             the account to, got {legal:?}"
        );
        let refund = text(&terms["supportTerm"], "refundPolicyDescription");
        assert!(
            !refund.is_empty(),
            "case {case:?}: the support term must state the refund policy of the offer's \
             charges, got {:?}",
            terms["supportTerm"]
        );
        priced += 1;
    }
    assert!(
        priced > 0,
        "the published catalog must carry at least one model offered under a provider's own \
         terms, got {priced}"
    );
}

#[tokio::test]
async fn the_terms_of_an_offer_are_published_rather_than_minted_per_read() {
    let emulator = emulator();
    // Both spellings of the id `BedrockModelId` admits reach the same published model, and a
    // second read of either reports the same terms: the terms belong to the offer, not to the
    // call that read it.
    let model = CATALOG
        .iter()
        .find(|model| bedrock::state::model_offered_under_agreement(model))
        .expect("the catalog must carry an agreement-bearing model");
    let bare = only_offer(&emulator, model.model_id, model.model_id).await;
    let again = only_offer(&emulator, model.model_id, model.model_id).await;
    assert_eq!(
        bare, again,
        "case {:?}: a second read must report the same offer, got {again:?}",
        model.model_id
    );
    if model.model_id.matches(':').count() < 2 {
        let qualified = format!("{}:24k", model.model_id);
        let variant = only_offer(&emulator, &qualified, &qualified).await;
        assert_eq!(
            variant.get("termDetails"),
            bare.get("termDetails"),
            "case {qualified:?}: a qualified variant is offered on the published model's own \
             terms, got {variant:?}"
        );
    }
}
