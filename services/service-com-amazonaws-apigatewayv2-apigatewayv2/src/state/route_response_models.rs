// SPDX-License-Identifier: CC0-1.0

//! What a `RouteResponse` that names RESPONSE MODELS has to carry beside them, and the
//! sentence API Gateway refuses one that does not with.
//!
//! A module of its own under [`crate::state`], because more than one operation writes
//! `RouteResponse$ResponseModels` — `CreateRouteResponse` and `UpdateRouteResponse` — so both
//! hold it to one requirement and word the refusal in one sentence. [`crate::state`]
//! re-exports every public item here, so a handler reaches them the way it reaches the rest
//! of this service's state helpers.
//!
//! A route response's response models are a MAP ("The response models for the route
//! response", keyed by content type), and what picks the entry a reply is validated against
//! is the sibling member: `ModelSelectionExpression`, "the model selection expression for the
//! route response" — a selection expression whose "result is compared against one or more
//! selection keys to find a matching key" (`SelectionExpression`, `SelectionKey`). So a
//! record carrying models and no expression carries bindings nothing could ever select, and
//! the service refuses the write rather than storing a response-model binding the api could
//! not use at invoke time.
//!
//! A map a request sent EMPTY names no model, so it binds nothing and needs nothing to select
//! among: it is accepted whatever the expression, the same reading of an empty map every
//! other writer of a collection member in this service applies
//! ([`super::route_response_parameters`]).
//!
//! The requirement is about the RECORD, so a patch weighs the record it would leave behind:
//! supplying models for a response that carries no expression is refused, and so is clearing
//! the expression of a response whose models stay.

/// How API Gateway words the refusal of a route response that names response models with no
/// expression to select one by.
///
/// Fixed text in full: the sentence states the requirement and interpolates nothing of the
/// request — neither the content types the map keys nor the models it names.
pub const MODEL_SELECTION_EXPRESSION_REQUIRED_MESSAGE: &str =
    "If response models are provided, then a model selection expression should be provided \
     as well.";

/// `Ok(())`, or why this route response cannot be stored — the message for the writing
/// operation's `BadRequestException`, 400.
///
/// `names_models` is whether the record ends up carrying ANY response model, and
/// `selects_a_model` whether it carries a model selection expression to pick one by (an
/// expression carried empty is no expression: it asks for the stored one to be removed, which
/// is how every optional string member of this service's patches reads one,
/// [`crate::state::cleared_by_empty`]).
///
/// Shared by every writer of a route response, so the create and a later patch cannot differ.
pub fn validate_route_response_models(
    names_models: bool,
    selects_a_model: bool,
) -> Result<(), &'static str> {
    if !names_models || selects_a_model {
        return Ok(());
    }
    Err(MODEL_SELECTION_EXPRESSION_REQUIRED_MESSAGE)
}

#[cfg(test)]
mod tests {
    use super::{validate_route_response_models, MODEL_SELECTION_EXPRESSION_REQUIRED_MESSAGE};

    #[test]
    fn response_models_are_stored_only_beside_an_expression_that_selects_one() {
        // The rows span what the rule generalises over: whether the record names any model
        // at all and whether it carries an expression to select one by.
        let cases: &[(bool, bool, bool)] = &[
            (true, true, true),
            (true, false, false),
            // A record naming no model binds nothing, so it needs nothing to select among.
            (false, false, true),
            (false, true, true),
        ];
        for (names_models, selects_a_model, expected) in cases {
            let validated = validate_route_response_models(*names_models, *selects_a_model);
            assert_eq!(
                validated.is_ok(),
                *expected,
                "case (names models {names_models}, selects a model {selects_a_model}): \
                 expected accepted {expected}, got {validated:?}"
            );
            if !*expected {
                assert_eq!(
                    validated,
                    Err(MODEL_SELECTION_EXPRESSION_REQUIRED_MESSAGE),
                    "case (names models {names_models}, selects a model {selects_a_model}): \
                     expected the one refusal sentence, got {validated:?}"
                );
            }
        }
    }
}
