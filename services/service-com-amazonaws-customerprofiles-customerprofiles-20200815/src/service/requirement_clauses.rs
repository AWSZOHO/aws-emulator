// SPDX-License-Identifier: CC0-1.0

//! The two halves of a constraint clause this SERVICE chooses, in one place: the expression
//! a `@pattern` requirement quotes back, and which clauses state no value at all.
//!
//! Everything else about a refused input — the envelope, the member paths, the requirement
//! wording, the clause count — belongs to the framework's own walk and to the shared
//! renderer (`service_common::validation_message`), so it cannot differ per clause or per
//! layer. These two can, and both layers that word a refusal of this service's input ask
//! this module rather than deciding for themselves: the wrapper every modelled operation is
//! served behind ([`super::modelled_refusal`]) and the service-level seam
//! (`Service::override_refusal`) a request that layer did not reach falls through to.
//!
//! ## The expression a `@pattern` clause quotes
//!
//! A clause states the expression the SERVICE publishes for the violated member's target
//! TYPE. That is the type's own modelled expression — anchors and all — for every type of
//! this model but the ones [`PUBLISHED_PATTERNS`] records, where the live service's own
//! refusals quote a different expression for the same check. It is a property of the TYPE,
//! computed from the modelled expression itself, so every member targeting one type is
//! stated alike and a type the model gains needs no entry anywhere.
//!
//! WHAT THIS REPLACED, and why the rendering is not read off the request: this service used
//! to quote the modelled expression for a value bound to the request URI and drop the
//! whole-value anchors for a BODY member. The recorded refusals do not divide that way —
//! `displayName`'s expression is quoted WITH its anchors for a body member, while
//! `uuid`'s is quoted without them for another body member — so the binding a value
//! travelled in decides nothing here, and a per-type record of what the service publishes
//! is what the evidence supports. The CHECK always runs the model's pattern as written;
//! only the quoting differs.
//!
//! ## The clauses that state no value
//!
//! This service answers a refused input in one of TWO report forms, and which one is a
//! property of the API SURFACE the operation belongs to rather than of the member, the
//! binding or the constraint class:
//!
//! * the form its recommender and Predictive Intent surfaces answer — the operations bound
//!   under the recommender resources and under the intent resources ([`states_no_value`]) —
//!   names the member and the requirement and states NO value: `Value at 'maxResults' failed
//!   to satisfy constraint: Member must have value less than or equal to 100`;
//! * the form every other operation answers quotes the value the request carried in front of
//!   the member: `Value '0' at 'maxResults' failed to satisfy constraint: Member must have
//!   value greater than or equal to 1`.
//!
//! Both forms carry the same envelope, the same member paths and the same requirements, so a
//! surface is the only thing that chooses between them, and both are asked for here rather
//! than decided per operation or per class.
//!
//! Inside the quoting form the ONE exception is a member the model marks `@sensitive`, whose
//! value the service never discloses ([`super::modelled_refusal::withholds_value`], read off
//! the model itself).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use serde_json::Value;
use smithy_server_runtime::Violation;

/// The modelled `@pattern` expressions this service does NOT publish as the snapshot writes
/// them, each with the expression its own refusals quote: `(the model's, the service's)`.
///
/// One row per TYPE whose published expression differs, keyed by the modelled expression —
/// which is what identifies the type to a violation, since the walk carries the constraint
/// and not the shape it came from. Every expression absent from here is quoted exactly as
/// the model declares it.
///
/// The one row: the 32-character lower-case hex id (`com.amazonaws.customerprofiles#uuid`,
/// `smithy_query(query="shape", shape="uuid")`), which the service's own refusals of a
/// profile id quote without the whole-value anchors the model wraps it in.
const PUBLISHED_PATTERNS: &[(&str, &str)] = &[("^[a-f0-9]{32}$", "[a-f0-9]{32}")];

/// The expression a clause about `modelled` quotes: what this service publishes for the type
/// that declares it (see the module docs).
#[must_use]
pub fn published_pattern(modelled: &str) -> String {
    PUBLISHED_PATTERNS
        .iter()
        .find(|(declared, _)| *declared == modelled)
        .map_or_else(|| modelled.to_string(), |(_, published)| (*published).to_string())
}

/// Whether the clause for `violation` states NO value, for an operation this service does not
/// know — the service-level seam a request no wrapped operation served falls through to: only
/// a member the model marks `@sensitive` (see the module docs), whatever constraint class it
/// broke, which is the form most of this service's surfaces answer in.
///
/// Every modelled operation IS served behind that wrapper
/// (`super::modelled_refusal::REFUSED_AS_MODELLED`, pinned against the model by this crate's
/// suite), so the operation-keyed form below is what a request to one of them is stated in and
/// this entry point is the fallback for a refusal no operation was named for.
#[must_use]
pub fn withholds_value(violation: &Violation) -> bool {
    super::modelled_refusal::withholds_value(&violation.path)
}

/// Whether the clause `operation` states for `violation` carries NO value: because that
/// operation answers the valueless report form ([`states_no_value`]), or because the model
/// marks the member it names `@sensitive` (see the module docs).
///
/// The ONE decision both halves rest on, asked per clause by the wrapper every modelled
/// operation is served behind, so neither can word one clause two ways.
#[must_use]
pub fn withholds_value_of(operation: &str, violation: &Violation) -> bool {
    states_no_value(operation) || withholds_value(violation)
}

/// The path segments the recommender resources of this service are reached under, as the
/// model spells them: the recommendation collections, the recommenders themselves, and every
/// resource OF a recommender, which the model spells `recommender-<kind>`
/// (`recommender-schemas`, `recommender-filters`, `recommender-recipes`).
const RECOMMENDATION_SEGMENTS: &[&str] = &["recommendations", "recommenders"];

/// The prefix a resource OF a recommender is spelled with, so a kind the model gains needs no
/// entry above.
const RECOMMENDER_OF_SEGMENT_PREFIX: &str = "recommender-";

/// The path segments the Predictive Intent resources of this service are reached under, as
/// the model spells them: the intent definition of an intent domain and everything addressed
/// under it, and the catalogue of intent types a definition can configure
/// (`smithy_query(query="operation", operation="PutIntentDefinition,ListIntentTypes")`).
const INTENT_SEGMENTS: &[&str] = &["intents", "intent-types"];

/// The operations of the surfaces of this service whose clauses state no value, by the
/// operation shape name the routing key resolves — read off the model's own `@http` URIs
/// rather than listed here, so an operation the model gains on one of those surfaces needs no
/// entry anywhere.
static VALUELESS_REPORT_FORM: LazyLock<BTreeSet<String>> =
    LazyLock::new(|| valueless_surfaces(super::modelled_refusal::model_json()));

/// Whether `operation` answers the report form whose clauses state NO value: the operations
/// of this service's recommender and Predictive Intent surfaces (see the module docs).
#[must_use]
pub fn states_no_value(operation: &str) -> bool {
    VALUELESS_REPORT_FORM.contains(operation)
}

/// Whether `uri` — a modelled `@http` URI — names one of this service's recommender
/// resources, which is what puts the operation bound to it on the recommender surface.
///
/// A segment of the URI must BE one of those resources: a segment that merely opens with the
/// same letters is not one, so only the spellings the model uses for a recommender resource
/// ([`RECOMMENDATION_SEGMENTS`], [`RECOMMENDER_OF_SEGMENT_PREFIX`]) decide the surface.
fn names_a_recommender_resource(uri: &str) -> bool {
    uri.split('/').any(|segment| {
        RECOMMENDATION_SEGMENTS.contains(&segment)
            || segment.starts_with(RECOMMENDER_OF_SEGMENT_PREFIX)
    })
}

/// Whether `uri` — a modelled `@http` URI — names one of this service's Predictive Intent
/// resources, which is what puts the operation bound to it on the intent surface.
///
/// Read off the URI's segments exactly as [`names_a_recommender_resource`] reads the
/// recommender ones, so a segment that merely opens with the same letters names no intent
/// resource.
fn names_an_intent_resource(uri: &str) -> bool {
    uri.split('/')
        .any(|segment| INTENT_SEGMENTS.contains(&segment))
}

/// Whether `uri` names a resource of a surface whose clauses state no value.
fn names_a_valueless_surface_resource(uri: &str) -> bool {
    names_a_recommender_resource(uri) || names_an_intent_resource(uri)
}

/// Every operation `model` binds to a URI naming a resource of one of those surfaces, by its
/// shape name without the namespace — the key the routing table and the refusal wrapper use.
///
/// A model this cannot read leaves the set EMPTY, which is the fail-safe direction: every
/// clause then states its value, the form this service's other surfaces answer in.
fn valueless_surfaces(model: &str) -> BTreeSet<String> {
    let Ok(document) = serde_json::from_str::<Value>(model) else {
        return BTreeSet::new();
    };
    let Some(shapes) = document.get("shapes").and_then(Value::as_object) else {
        return BTreeSet::new();
    };
    shapes
        .iter()
        .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("operation"))
        .filter(|(_, shape)| {
            shape
                .pointer("/traits/smithy.api#http/uri")
                .and_then(Value::as_str)
                .is_some_and(names_a_valueless_surface_resource)
        })
        .map(|(id, _)| id.rsplit('#').next().unwrap_or(id).to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use smithy_server_runtime::ViolationKind;

    use super::*;

    /// RULE: the expression a clause quotes is the one the service publishes for the type
    /// that declares it — the modelled expression for every type but the one recorded
    /// published differently.
    #[test]
    fn a_pattern_is_quoted_as_this_service_publishes_it() {
        // (case, the modelled expression, the expression a clause quotes)
        for (case, modelled, quoted) in [
            (
                "the domain-name charset, published as modelled",
                "^[a-zA-Z0-9_-]+$",
                "^[a-zA-Z0-9_-]+$",
            ),
            (
                "a display name, published as modelled",
                r"^[a-zA-Z_][a-zA-Z_0-9-\s]*$",
                r"^[a-zA-Z_][a-zA-Z_0-9-\s]*$",
            ),
            (
                "a calculated-attribute name, published as modelled",
                "^[a-zA-Z_][a-zA-Z_0-9-]*$",
                "^[a-zA-Z_][a-zA-Z_0-9-]*$",
            ),
            (
                "a domain ARN, published as modelled",
                "^arn:[a-z0-9]{1,10}:profile$",
                "^arn:[a-z0-9]{1,10}:profile$",
            ),
            (
                "a profile id, published without the whole-value anchors",
                "^[a-f0-9]{32}$",
                "[a-f0-9]{32}",
            ),
            (
                "an expression this model does not declare",
                "^probe$",
                "^probe$",
            ),
        ] {
            let stated = published_pattern(modelled);
            assert_eq!(
                stated, quoted,
                "case {case:?}: expected the clause to quote {quoted:?}, got {stated:?}"
            );
        }
    }

    /// RULE: in the quoting report form a clause states the value the request carried
    /// whatever constraint class it broke — a `@range` bound included — and only a member the
    /// model marks `@sensitive` withholds it.
    #[test]
    fn only_a_sensitive_member_withholds_the_value() {
        // (case, the violation, whether its clause states no value)
        for (case, kind, withheld) in [
            ("a page size above the ceiling", ViolationKind::MaxValue("100".to_string()), false),
            ("a retention below the floor", ViolationKind::MinValue("1".to_string()), false),
            (
                "a value outside its pattern",
                ViolationKind::Pattern("^[a-zA-Z0-9_-]+$".to_string()),
                false,
            ),
            (
                "a value outside an enumerated set",
                ViolationKind::EnumValue(vec!["PROFILE_EXPLORER".to_string()]),
                false,
            ),
            ("a value over its length", ViolationKind::MaxLength(64), false),
            ("a required member the request omits", ViolationKind::MissingRequiredMember, false),
        ] {
            // `maxResults` is not a member the model marks `@sensitive`, so the class is
            // the only thing deciding here.
            let violation = Violation {
                path: "maxResults".to_string(),
                kind,
                value: Some("101".to_string()),
                sensitive: false,
            };
            assert_eq!(
                withholds_value(&violation),
                withheld,
                "case {case:?}: expected the clause to state {} value",
                if withheld { "no" } else { "the submitted" }
            );
            // The same violation, stated by an operation of each report form: the surface
            // decides it, whatever the class.
            for (operation, states_none) in [("ListRecommenders", true), ("ListDomains", false)] {
                assert_eq!(
                    withholds_value_of(operation, &violation),
                    states_none,
                    "case {case:?} on {operation}: expected the clause to state {} value",
                    if states_none { "no" } else { "the submitted" }
                );
            }
        }
    }

    /// RULE: the operations of this service's recommender and Predictive Intent surfaces
    /// state a clause in the valueless report form; every other operation quotes the value.
    ///
    /// Each surface is read off the model's own `@http` URIs
    /// (`smithy_query(query="operation", operation="ListRecommenders,ListRecommenderSchemas,
    /// ListRecommenderFilters,ListRecommenderRecipes,GetRecommender,SearchRecommendations,
    /// GetProfileRecommendations,ListIntentTypes,PutIntentDefinition,GetIntentDefinition,
    /// DeleteIntentDefinition,BatchGetIntentForProfile")`), so the rows below span the four
    /// recommender resources — the recommenders, their schemas, their filters, the recipes
    /// catalogue — the two recommendation paths and both intent resources, beside operations
    /// of every other surface of this service.
    #[test]
    fn the_recommender_and_intent_surfaces_are_the_ones_that_state_no_value() {
        // (the operation, whether its clauses state no value)
        for (operation, states_none) in [
            ("ListRecommenders", true),
            ("GetRecommender", true),
            ("CreateRecommender", true),
            ("StartRecommender", true),
            ("ListRecommenderSchemas", true),
            ("GetRecommenderSchema", true),
            ("ListRecommenderFilters", true),
            ("ListRecommenderRecipes", true),
            ("SearchRecommendations", true),
            ("GetProfileRecommendations", true),
            ("ListIntentTypes", true),
            ("PutIntentDefinition", true),
            ("GetIntentDefinition", true),
            ("DeleteIntentDefinition", true),
            ("BatchGetIntentForProfile", true),
            ("ListDomains", false),
            ("CreateDomain", false),
            ("UpdateDomain", false),
            ("ListIdentityResolutionJobs", false),
            ("SearchProfiles", false),
            ("ListRuleBasedMatches", false),
            ("CreateProfile", false),
            ("ListProfileObjectTypes", false),
            ("ListEventTriggers", false),
            ("ListSegmentDefinitions", false),
            ("AnOperationThisModelDoesNotDeclare", false),
        ] {
            assert_eq!(
                states_no_value(operation),
                states_none,
                "case {operation:?}: expected the operation to state {} value",
                if states_none { "no" } else { "the submitted" }
            );
        }
    }

    /// The surface is decided by the resource the URI names, not by the operation's name: a
    /// path segment that IS a resource of one of those surfaces puts the operation bound to
    /// it on the surface, wherever in the path it sits, and no other segment does — a segment
    /// that only opens with the same letters included.
    #[test]
    fn a_valueless_surface_is_recognised_from_the_path_it_is_reached_under() {
        // (case, the modelled URI, whether it names a resource of one of those surfaces)
        for (case, uri, valueless) in [
            ("the domain's recommenders", "/domains/{DomainName}/recommenders", true),
            (
                "one recommender",
                "/domains/{DomainName}/recommenders/{RecommenderName}",
                true,
            ),
            ("the schemas", "/domains/{DomainName}/recommender-schemas", true),
            ("the filters", "/domains/{DomainName}/recommender-filters", true),
            ("the recipes catalogue", "/recommender-recipes", true),
            ("a domain's recommendations", "/domains/{DomainName}/recommendations", true),
            (
                "a profile's recommendations, deepest in the path",
                "/domains/{DomainName}/profiles/{ProfileId}/recommendations",
                true,
            ),
            ("the intent-type catalogue", "/intent-types", true),
            (
                "one intent definition",
                "/domains/{DomainName}/intents/{IntentDomain}",
                true,
            ),
            (
                "the intents of a profile, deepest in the path",
                "/domains/{DomainName}/intents/{IntentDomain}/batch-get-for-profile",
                true,
            ),
            ("the domains collection", "/domains", false),
            ("a domain's profiles", "/domains/{DomainName}/profiles", false),
            (
                "the identity-resolution jobs",
                "/domains/{DomainName}/identity-resolution-jobs",
                false,
            ),
            ("the object-type templates", "/templates", false),
            (
                "a segment that only opens with the same letters",
                "/domains/{DomainName}/recommenderless",
                false,
            ),
            (
                "a segment that only opens with the intent letters",
                "/domains/{DomainName}/intentions",
                false,
            ),
        ] {
            assert_eq!(
                names_a_valueless_surface_resource(uri),
                valueless,
                "case {case:?} ({uri}): expected the URI {} a resource of a valueless surface",
                if valueless { "to name" } else { "not to name" }
            );
        }
    }
}
