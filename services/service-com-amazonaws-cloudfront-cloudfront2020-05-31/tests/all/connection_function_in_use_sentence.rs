// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a delete of a connection function a distribution still associates is refused
//! with, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. The rule: `CannotDeleteEntityWhileInUse` is ONE code over many resource
//! kinds, and the sentence served states the kind the request addressed and the REMEDY for it
//! — the connection function is associated with a distribution, and has to be disassociated
//! before it can be deleted — as the other in-use refusals of this service state theirs. The
//! sentence the model documents on the error shape ("The entity cannot be deleted while it is
//! in use.") states the condition for every kind sharing the code and is what the kinds with
//! no sentence of their own serve, so it is NOT what this surface answers.
//!
//! The whole sentence is fixed: what blocks the delete is a distribution association,
//! whichever distribution holds it, so neither the function addressed nor the distribution
//! holding it is any part of the text.
//!
//! The rows differ along what the rule generalises over: how the function is in use (one
//! distribution naming it, two distributions naming it, a function published to `LIVE` before
//! the delete) and the shape of the function itself (the lifecycle suite's create table rows,
//! which differ in name, runtime, comment, code and key value store association). The
//! harness, the create table, the publish and the delete are the connection function suites'
//! own, reused rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::connection_function_delete::delete_connection_function;
use crate::connection_function_lifecycle::{
    create_connection_function, create_table, describe_connection_function, key_value_store_arn,
    member, Create,
};
use crate::connection_function_publish::publish_connection_function;
use crate::distribution_lifecycle::{create_distribution, emulator, update_distribution, Answer};
use crate::distributions_by_connection_function::config_xml;

/// The sentence this surface refuses the in-use delete with, spelled out here so a wrong
/// constant in the crate cannot make these assertions pass.
const CONNECTION_FUNCTION_IN_USE: &str =
    "The specified connection function is currently associated with a distribution. You must \
     disassociate the connection function before you can delete it.";

/// The sentence the model documents on `CannotDeleteEntityWhileInUse`
/// (`smithy_query(query="doc", shape="CannotDeleteEntityWhileInUse")`), which this surface
/// must NOT answer with.
const MODELLED_ENTITY_IN_USE: &str = "The entity cannot be deleted while it is in use.";

/// How the function under test is in use.
#[derive(Clone, Copy, Debug)]
enum Holder {
    /// One distribution names the function.
    OneDistribution,
    /// Two distributions name the same function.
    TwoDistributions,
    /// One distribution names it, and the function has been published to `LIVE` first.
    PublishedToLive,
}

impl Holder {
    /// How many distributions this row has name the function.
    fn distributions(self) -> usize {
        match self {
            Self::OneDistribution | Self::PublishedToLive => 1,
            Self::TwoDistributions => 2,
        }
    }

    /// Whether the function is published to `LIVE` before the delete is attempted.
    fn published(self) -> bool {
        matches!(self, Self::PublishedToLive)
    }

    fn case(self) -> &'static str {
        match self {
            Self::OneDistribution => "one distribution names the function",
            Self::TwoDistributions => "two distributions name the function",
            Self::PublishedToLive => "a function published to LIVE that a distribution names",
        }
    }
}

/// Create the connection function `create` asks for, and answer its minted id beside the
/// version token of the `DEVELOPMENT` stage the create stored.
async fn create_one(router: &MultiServiceRouter, create: &Create) -> (String, String) {
    let answer = create_connection_function(router, &create.xml()).await;
    assert_eq!(
        answer.status, 201,
        "case {}: expected HTTP 201 from the create, got {} with {}",
        create.case, answer.status, answer.raw
    );
    let id = member(answer.root(), "Id", create.case, &answer.raw);
    (id, answer.header("etag").to_string())
}

/// The version token the `DEVELOPMENT` stage of `id` stands at, read back through the
/// describe — which is also the proof a refused delete removed nothing.
async fn development_etag(router: &MultiServiceRouter, id: &str) -> String {
    let answer = describe_connection_function(router, id, None).await;
    assert_eq!(
        answer.status, 200,
        "case reading back {id}: expected HTTP 200 from the describe, got {} with {}",
        answer.status, answer.raw
    );
    answer.header("etag").to_string()
}

/// Assert `answer` is the in-use refusal of this surface, stating the kind and the remedy and
/// carrying nothing of the request.
fn assert_in_use(answer: &Answer, case: &str, function_id: &str, holders: &[String]) {
    assert_eq!(
        answer.status, 409,
        "case {case}: expected HTTP 409, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "CannotDeleteEntityWhileInUse",
        "case {case}: expected CannotDeleteEntityWhileInUse, got {:?} in {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, CONNECTION_FUNCTION_IN_USE,
        "case {case}: expected the connection-function sentence, got {message:?}"
    );
    assert_ne!(
        message, MODELLED_ENTITY_IN_USE,
        "case {case}: the error shape's own documentation sentence must not be served here"
    );
    assert!(
        !message.contains(function_id),
        "case {case}: the sentence must not name the function ({function_id}), got {message:?}"
    );
    for holder in holders {
        assert!(
            !message.contains(holder),
            "case {case}: the sentence must not name the distribution holding it ({holder}), \
             got {message:?}"
        );
    }
}

/// A connection function a stored distribution configuration names cannot be deleted: the
/// refusal states the kind and the remedy, whichever way the function is in use and whatever
/// the function itself looks like, the function stays readable at its version, and the same
/// delete goes through once nothing names it.
#[tokio::test]
async fn the_in_use_delete_states_the_connection_function_and_the_remedy() {
    let router = emulator();
    let kvs_arn = key_value_store_arn(&router, "connection_function_in_use_store").await;
    let table = create_table(&kvs_arn);

    for (index, holder) in [
        Holder::OneDistribution,
        Holder::TwoDistributions,
        Holder::PublishedToLive,
    ]
    .into_iter()
    .enumerate()
    {
        // One row of the create table per holder shape, so the sentence is asserted over
        // functions that differ in every member a create carries.
        let row = &table[index % table.len()];
        let mut create = row.clone();
        create.name = format!("in_use_sentence_{index}");
        let case = format!("{} / {}", holder.case(), row.case);

        let (function_id, created_etag) = create_one(&router, &create).await;
        let mut current_etag = created_etag.clone();
        if holder.published() {
            let published =
                publish_connection_function(&router, &function_id, &current_etag).await;
            assert_eq!(
                published.status, 200,
                "case {case}: expected HTTP 200 from the publish, got {} with {}",
                published.status, published.raw
            );
            current_etag = development_etag(&router, &function_id).await;
        }

        // The distributions that name the function, each by the id the create minted.
        let mut holders: Vec<String> = Vec::new();
        let mut holder_etags: Vec<String> = Vec::new();
        let mut references: Vec<String> = Vec::new();
        for ordinal in 0..holder.distributions() {
            let reference = format!("in-use-sentence-{index}-{ordinal}");
            let created =
                create_distribution(&router, &config_xml(&reference, Some(&function_id))).await;
            assert_eq!(
                created.status, 201,
                "case {case}: expected HTTP 201 creating the distribution, got {} with {}",
                created.status, created.raw
            );
            holders.push(
                created
                    .root()
                    .find_text("Id")
                    .unwrap_or_default()
                    .to_string(),
            );
            holder_etags.push(created.header("etag").to_string());
            references.push(reference);
        }

        let refused = delete_connection_function(&router, &function_id, &current_etag).await;
        assert_in_use(&refused, &case, &function_id, &holders);

        // The refused delete removed nothing: the function still stands at its version.
        let still = development_etag(&router, &function_id).await;
        assert_eq!(
            still, current_etag,
            "case {case}: the refused delete must leave the function at its version, got \
             {still:?}"
        );

        // Each distribution gives up the association in turn; while ANY of them still names
        // the function the refusal is the same sentence.
        for (ordinal, holder_id) in holders.clone().into_iter().enumerate() {
            let updated = update_distribution(
                &router,
                &holder_id,
                &config_xml(&references[ordinal], None),
                Some(&holder_etags[ordinal]),
            )
            .await;
            assert_eq!(
                updated.status, 200,
                "case {case}: expected HTTP 200 removing the association, got {} with {}",
                updated.status, updated.raw
            );
            if ordinal + 1 < holders.len() {
                let still_refused =
                    delete_connection_function(&router, &function_id, &current_etag).await;
                assert_in_use(&still_refused, &case, &function_id, &holders);
            }
        }

        // Nothing names it any more, so the same delete goes through.
        let deleted = delete_connection_function(&router, &function_id, &current_etag).await;
        assert_eq!(
            deleted.status, 204,
            "case {case}: expected HTTP 204 once nothing names the function, got {} with {}",
            deleted.status, deleted.raw
        );
    }
}
