// SPDX-License-Identifier: CC0-1.0

//! The `$util.transform` helpers a mapping template may call — the transformation family of
//! the AppSync resolver mapping-template utility reference, "to simplify the creation of
//! resolvers for the data sources".
//!
//! Every helper of the family reads ONE language: a filter stated as an object — one entry per
//! attribute, whose value names the operators that attribute is compared under, with `and`, `or`
//! and `not` grouping entries ([`filter_object`]) — and what each writes from it is the document
//! the data source it is named for carries that filter in:
//!
//! * `toDynamoDBFilterExpression` / `toDynamoDBConditionExpression` write the `{expression,
//!   expressionNames, expressionValues}` document a DynamoDB request object carries, built by
//!   the one reading of that language against a request object
//!   ([`super::super::dynamodb::helpers::published_filter_expression`]);
//! * `toSubscriptionFilter` writes the `filterGroup` a subscription is filtered by
//!   ([`subscription_filter`]), which `extensions.setSubscriptionFilter` installs;
//! * `toElasticsearchQueryDSL` / `toOpenSearchQueryDSL` write the `bool` query of the OpenSearch
//!   query DSL ([`query_dsl`]).
//!
//! A helper answering a DOCUMENT of a data source answers it as JSON TEXT, which is why a
//! template that wants to read a member of it parses the answer first
//! (`$util.parseJson($util.transform.…)`) and one that forwards it whole passes the text
//! straight into the request object it is writing. The subscription filter is the exception: it
//! is a value a resolver hands to another call rather than text it writes into a document, so it
//! is answered as the object that call takes.
//!
//! What IS this module's is the one thing those readings do not decide: how a filter a
//! transformation cannot be built from is reported. It FAILS the field being resolved rather
//! than the evaluation — the helper raises the error class AppSync classifies a transformation
//! failure under ([`FILTER_ERROR_TYPE`]), naming what could not be built and stating the input it
//! was handed as the Java collections a resolver runs over write themselves — so a client
//! branching on `errorType` tells a filter failure apart from an authorization denial or a
//! resolver-authored error. The translation's own sentence is not carried: AWS words this
//! failure from the input, not from the clause the walk stopped at.
//!
//! Nothing here reads or writes any state: a helper is a pure transformation of the value the
//! call was made with.

use ::serde_json::Value as Json;

use super::super::dynamodb::helpers::{
    published_condition_expression, published_filter_expression,
};
use super::utilities::{Answer, Raised};

/// The one reading of the filter language every helper of this family writes from.
mod filter_object;

/// The subscription filter one of them writes.
mod subscription_filter;

/// The OpenSearch query DSL two of them write.
mod query_dsl;

/// What one `$util.transform.<helper>` call came to, or `None` when `helper` names no
/// helper of this family — which the registry ([`super::utilities`]) reports as the fault
/// naming it.
pub fn call(helper: &str, args: &[Json]) -> Option<Answer> {
    let stated = args.first().cloned().unwrap_or(Json::Null);
    // The document each helper writes, beside WHAT it was writing — which the failure names.
    let (built, writing) = match helper {
        TO_FILTER_EXPRESSION => (
            published_filter_expression(&stated).ok().map(encoded),
            DYNAMODB_FILTER_EXPRESSION,
        ),
        TO_CONDITION_EXPRESSION => (
            published_condition_expression(&stated).ok().map(encoded),
            DYNAMODB_FILTER_EXPRESSION,
        ),
        // The further parameters this helper takes travel with it: the attributes to leave out
        // and the rules to add ([`subscription_filter::document`]).
        TO_SUBSCRIPTION_FILTER => (
            subscription_filter::document(&stated, args.get(1), args.get(2)),
            SUBSCRIPTION_FILTER,
        ),
        TO_ELASTICSEARCH_QUERY_DSL | TO_OPENSEARCH_QUERY_DSL => {
            (query_dsl::document(&stated).map(encoded), QUERY_DSL)
        }
        _ => return None,
    };
    Some(match built {
        Some(document) => Answer::Value(document),
        // The failure is the FIELD's: it carries the class AppSync classifies a
        // transformation failure under and states the input it could not build an
        // expression from, which is what the caller has to change.
        None => Answer::Raised(Raised {
            message: format!("{GENERATING}{writing}{FROM_INPUT}{}", written(&stated)),
            error_type: Some(FILTER_ERROR_TYPE.to_string()),
            ..Raised::default()
        }),
    })
}

/// A document answered as the JSON TEXT of it, which is what a helper of a data source answers.
fn encoded(document: Json) -> Json {
    Json::String(document.to_string())
}

/// `value` written the way the Java collections an AppSync resolver runs over write
/// themselves — a map as `{name=value}`, a list as `[element, element]` and a string as its
/// own text — which is how the failure of a transformation states the input it was handed.
///
/// The walk stops at the depth the translation itself reads a filter to
/// ([`MAX_STATED_DEPTH`]), writing a composite past it as the empty one: the input is
/// caller-supplied, so what it costs the host's stack is bounded here rather than by how
/// deeply the caller nested it.
fn written(value: &Json) -> String {
    written_to_depth(value, 0)
}

/// See [`written`].
fn written_to_depth(value: &Json, depth: usize) -> String {
    match value {
        Json::Null => "null".to_string(),
        Json::Bool(decided) => decided.to_string(),
        Json::Number(count) => count.to_string(),
        Json::String(text) => text.clone(),
        Json::Array(_) | Json::Object(_) if depth > MAX_STATED_DEPTH => match value {
            Json::Array(_) => "[]".to_string(),
            _ => "{}".to_string(),
        },
        Json::Array(elements) => format!(
            "[{}]",
            elements
                .iter()
                .map(|element| written_to_depth(element, depth.saturating_add(1)))
                .collect::<Vec<String>>()
                .join(", ")
        ),
        Json::Object(members) => format!(
            "{{{}}}",
            members
                .iter()
                .map(|(name, member)| format!(
                    "{name}={}",
                    written_to_depth(member, depth.saturating_add(1))
                ))
                .collect::<Vec<String>>()
                .join(", ")
        ),
    }
}

/// How deeply the input a refusal states is walked, which is the depth the translation reads a
/// filter to: a bound of this emulator's own, as every other ceiling an evaluation is held to.
const MAX_STATED_DEPTH: usize = 16;

/// The helpers of this family: the filter a DynamoDB selection applies and the condition a
/// write holds over, each built from the object a caller stated it as; the subscription filter a
/// subscribe-time handler installs; and the OpenSearch query DSL, under both names the family
/// publishes it by.
const TO_FILTER_EXPRESSION: &str = "toDynamoDBFilterExpression";
/// See [`TO_FILTER_EXPRESSION`].
const TO_CONDITION_EXPRESSION: &str = "toDynamoDBConditionExpression";
/// See [`TO_FILTER_EXPRESSION`].
const TO_SUBSCRIPTION_FILTER: &str = "toSubscriptionFilter";
/// See [`TO_FILTER_EXPRESSION`].
const TO_ELASTICSEARCH_QUERY_DSL: &str = "toElasticsearchQueryDSL";
/// See [`TO_FILTER_EXPRESSION`].
const TO_OPENSEARCH_QUERY_DSL: &str = "toOpenSearchQueryDSL";

/// The fixed text a transformation that could not be made states, either side of what the
/// helper was writing, and the class AppSync classifies such a failure under — what a client
/// branching on `errorType` reads a filter failure as.
const GENERATING: &str = "Error generating ";
/// See [`GENERATING`].
const FROM_INPUT: &str = " from input - ";
/// What each helper of the family was writing, as that sentence names it.
const DYNAMODB_FILTER_EXPRESSION: &str = "DynamoDB filter expression";
/// See [`DYNAMODB_FILTER_EXPRESSION`].
const SUBSCRIPTION_FILTER: &str = "subscription filter";
/// See [`DYNAMODB_FILTER_EXPRESSION`].
const QUERY_DSL: &str = "OpenSearch query DSL";
/// See [`GENERATING`].
pub const FILTER_ERROR_TYPE: &str = "DynamoDBFilterError";
