// SPDX-License-Identifier: CC0-1.0

//! How IoT SiteWise states the refusal the framework hands it for a request that
//! broke one of the model's own rules.
//!
//! The framework hands the service that refusal STRUCTURALLY — one
//! [`Violation`] per constraint the request broke, carrying the member path, the
//! requirement it failed and the value it held — and leaves the words to the
//! service, because no model records them. The envelope
//! (`N validation error(s) detected: `), the member paths and every requirement's
//! wording are the framework's and the shared home's, so nothing about them can
//! drift per crate. What this module decides is the four things THIS service's
//! report does differently:
//!
//! 1. a clause of a refusal from the CONTROL plane or the Monitor plane names the
//!    member and the requirement and states NO VALUE — neither the value a present
//!    member sent nor the `null` the framework writes for a member that was not
//!    there at all — while the DATA endpoint's quotes the value it rejected, as does
//!    the frontend the model binds under a dated path
//!    ([`super::endpoints::served_under_a_dated_path`]): the frontends word this
//!    report differently, and which of them answered is read off the model
//!    ([`super::endpoints`]). What a quoting clause states is the value the REQUEST
//!    carried, so where the only rendering the walk has for it is its own summary of
//!    a value it has no text for — a collection's size, a blob's byte count — the
//!    clause states none of it ([`summarised_by_the_walk`]).
//! 2. an enumerated type's value set is listed in the order the set's own hash
//!    table is walked
//!    (`service_common::validation_message::in_hashed_enum_order`), which is not the
//!    order the model declares the type's values in.
//! 3. a member that broke SEVERAL of its requirements states the LENGTH FLOOR it fell
//!    under first, then the expression it had to match, then every other requirement
//!    (`service_common::validation_message::in_length_floor_first_order`) — except for
//!    the shapes whose refusals state that EXPRESSION first
//!    ([`PATTERN_FIRST_EXPRESSIONS`]), which is reference data about the shape.
//! 4. the expression a `@pattern` requirement quotes is the one the ANSWERING
//!    endpoint publishes for the member's shape ([`published_expression_at`]).
//!
//! A fifth thing is not this service's choice but AWS's, and the whole refusal is
//! handed to the shared home that states it: a constraint one of a COLLECTION's
//! elements broke is stated at the collection MEMBER — no position and no `member`
//! step — with the element shape's whole constraint set nested inside
//! `Member must satisfy constraint: [ … ]`, while a violation on the collection
//! itself, or on a member inside a STRUCTURE element, keeps its own path. The set is
//! read off the input shape being read ([`super::input_shape::element_set`]),
//! because a refusal carries only the constraint that failed.
//!
//! Nothing here is keyed to an operation, a member name or a value: each rule is
//! applied to whatever violation the walk produced, so it holds for every
//! constrained member of every operation — the `@range` on a `maxResults`, the
//! `@length` and the expression on an id or a client token, the enumerated type of
//! a property's data type, and a member of a list element alike.
//!
//! The clauses themselves are stated over the violations the walk found PLUS the
//! requirement that walk declares but cannot apply
//! ([`super::input_shape::with_unapplied_patterns`]), so a member that broke its
//! expression and one of its bounds is reported with both.

use ::aws_smithy_schema::Schema;
use ::service_common::validation::{unanchored, unanchored_at_the_close};
use ::service_common::validation_message::{
    aws_validation_refusal_over_collections_stating_quoting_withholding_violations,
    blob_byte_count, in_hashed_enum_order, in_length_floor_first_order, in_pattern_first_order,
    list_item_count, map_entry_count,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The sentence a refusal that names no member at all is stated with: this
/// service's own description of its client-input error
/// (`smithy_query(query="shape", shape="InvalidRequestException")`). Reached only
/// for an empty violation list, which carries no member to name.
const THE_REQUEST_IS_NOT_VALID: &str = "The request isn't valid.";

/// The expressions the endpoints OTHER than the data plane publish WITHOUT the `$`
/// that CLOSES them, keyed by the expression, because what is published belongs to
/// the member's SHAPE and so holds for every member targeting it — in any operation
/// of those endpoints, in whatever binding carried the value.
///
/// A `CustomID` reference is published that way: its text is an alternation of two
/// self-anchored branches, and those endpoints quote it less the anchor that closes
/// the second. Every other expression of this model is quoted there exactly as the
/// model declares it, anchors included (`AssetModelVersionFilter`'s
/// `^(LATEST|ACTIVE)$` is one). Which of the two a shape is published with cannot be
/// read off the text — both are spelled `^…$` — so it is reference data about the
/// shape; the DROP itself is the shared home's, called rather than restated. The
/// DATA endpoint publishes neither anchor of a wrapping pair, which is a rule about
/// the ENDPOINT rather than about one shape ([`published_expression_at`]).
const PUBLISHED_UNANCHORED_AT_THE_CLOSE: [&str; 1] = [crate::state::CUSTOM_ID_PATTERN];

/// The `@pattern` the model declares on `ClientToken`, verbatim
/// (`smithy_query(query="shape", shape="ClientToken")`).
///
/// Transcribed because what this module decides about an expression is keyed by the
/// expression itself; the CHECK is the model's own trait, as written.
const CLIENT_TOKEN_PATTERN: &str = r"^\S{36,64}$";

/// The expressions those endpoints publish without the PAIR of anchors the model
/// wraps them in, keyed by the expression for the reason the list above is: what is
/// published belongs to the member's SHAPE, so it holds for every member targeting
/// it.
///
/// `ClientToken`'s is one: a refusal of a `clientToken` that fell under its length
/// floor quotes `\S{36,64}`, the expression itself. Which of the three renderings a
/// shape is published with cannot be read off the text — all of them are spelled
/// `^…$` — so it is reference data about the shape; the DROP itself is the shared
/// home's, called rather than restated.
const PUBLISHED_UNANCHORED: [&str; 1] = [CLIENT_TOKEN_PATTERN];

/// `regex` as every endpoint OTHER than the data plane publishes it, which is what
/// a `@pattern` requirement of one of their operations quotes back.
///
/// The CHECK always runs the model's expression as written; only this rendering
/// decides how it is quoted. Every caller that states such a requirement — the
/// boundary's report below and the operations that state a reference's syntax
/// themselves ([`crate::state::custom_id_clause`]) — goes through here, so one
/// expression cannot be published two ways by one endpoint.
#[must_use]
pub fn published_expression(regex: &str) -> String {
    if PUBLISHED_UNANCHORED_AT_THE_CLOSE.contains(&regex) {
        return unanchored_at_the_close(regex);
    }
    if PUBLISHED_UNANCHORED.contains(&regex) {
        return unanchored(regex);
    }
    regex.to_string()
}

/// `regex` as the endpoint that ANSWERED publishes it.
///
/// The DATA endpoint publishes an expression without the pair of anchors the model
/// wraps a whole-value expression in — the `^` that opens it and the `$` that
/// closes it — so what it quotes is the expression itself; the drop is the shared
/// home's one reading of that pair, called rather than restated. Every other
/// endpoint publishes what [`published_expression`] states. Which endpoint answered
/// is the model's own classification of the operation ([`super::endpoints`]), so
/// this is keyed to no operation, member or value.
#[must_use]
pub fn published_expression_at(data_endpoint: bool, regex: &str) -> String {
    if data_endpoint {
        return unanchored(regex);
    }
    published_expression(regex)
}

/// The violations one report is stated over, in the order it states them: those the
/// walk found plus the requirement it could not apply, each member's clauses in the
/// order that member's SHAPE states them ([`in_stated_requirement_order`]), and each
/// enumerated value set in the order this service lists one.
///
/// The `@pattern` RENDERING is not applied here: the report below hands
/// [`published_expression`] to the shared home, which quotes every clause's
/// expression through it — the nested set a clause states at a collection member
/// included.
fn restated(violations: &[Violation]) -> Vec<Violation> {
    let restored = super::input_shape::with_unapplied_patterns(violations);
    in_stated_requirement_order(&restored)
        .iter()
        .map(in_hashed_enum_order)
        .collect()
}

/// The expressions whose SHAPE states the EXPRESSION a value failed ahead of the
/// length floor it fell under, keyed by the expression itself for the reason the
/// rendering lists above are: what a refusal states belongs to the member's shape, so
/// it holds for every member targeting it, in any operation and whatever binding
/// carried the value.
///
/// `CustomID`'s is the one (`crate::state::CUSTOM_ID_PATTERN`): a reference that is both
/// too short and outside its alternation is refused by the alternation first, while a
/// value of a shape this list does not name — the modelled `ID` a dataset is addressed
/// by, a `ClientToken` — is refused by its floor first and then by its expression.
/// Which order a shape states cannot be read off its text, so it is reference data about
/// the shape; a shape later observed to state its expression first needs its own entry
/// here.
const PATTERN_FIRST_EXPRESSIONS: [&str; 1] = [crate::state::CUSTOM_ID_PATTERN];

/// `violations` with each member's clauses in the order that member's shape states
/// its requirements, and the members themselves left where the walk found them.
///
/// Both orders are the shared home's, called rather than restated
/// (`service_common::validation_message::in_pattern_first_order` and its
/// `in_length_floor_first_order` variant); what this decides is WHICH of them one
/// member's clauses take, which is the shape's
/// ([`PATTERN_FIRST_EXPRESSIONS`]). A member whose clauses carry no expression at all
/// has one clause per requirement and nothing to order, so either order answers the
/// same for it.
///
/// The sort that puts the members back is STABLE, so the clause order each group was
/// given survives it, and the key is each member's FIRST position in the report the
/// walk produced.
fn in_stated_requirement_order(violations: &[Violation]) -> Vec<Violation> {
    let pattern_first = members_stating_the_expression_first(violations);
    let (expression, floor): (Vec<Violation>, Vec<Violation>) = violations
        .iter()
        .cloned()
        .partition(|violation| pattern_first.contains(&violation.path.as_str()));
    let mut stated: Vec<Violation> = in_length_floor_first_order(&floor)
        .into_iter()
        .chain(in_pattern_first_order(&expression))
        .cloned()
        .collect();
    let mut found_at: ::std::collections::HashMap<&str, usize> =
        ::std::collections::HashMap::with_capacity(violations.len());
    for (position, violation) in violations.iter().enumerate() {
        found_at.entry(violation.path.as_str()).or_insert(position);
    }
    stated.sort_by_key(|violation| {
        found_at
            .get(violation.path.as_str())
            .copied()
            .unwrap_or(usize::MAX)
    });
    stated
}

/// The members of this report whose shape states its expression ahead of its length
/// floor, read off the EXPRESSION each of them was refused by
/// ([`PATTERN_FIRST_EXPRESSIONS`]) rather than off the member's name, so the order
/// follows the shape wherever a member targets it.
fn members_stating_the_expression_first(
    violations: &[Violation],
) -> ::std::collections::HashSet<&str> {
    violations
        .iter()
        .filter_map(|violation| match &violation.kind {
            ViolationKind::Pattern(expression)
                if PATTERN_FIRST_EXPRESSIONS.contains(&expression.as_str()) =>
            {
                Some(violation.path.as_str())
            }
            _ => None,
        })
        .collect()
}

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// EVERY constraint refusal is restated, with no fall-through: the code travels with
/// the message, and a refusal this service declined to word would be answered with
/// the framework's default code, `ValidationException`, which names no shape of this
/// model at all — so no generated SDK exception class exists for it and a client's
/// `except InvalidRequestException` never fires. An authentication refusal is the
/// emulator's rather than this service's, and keeps the framework's 403 wording.
///
/// Only the CODE is this service's as a whole: the message is the shared home's
/// rendering of AWS's report over the violations above, in the dialect of the
/// ENDPOINT that answered — the data plane and the dated path state the value they
/// rejected and the other paths withhold it, and only the data plane quotes an
/// expression without the anchors the model wraps it in.
pub(super) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    Some(Refused {
        code: super::INVALID_REQUEST.to_string(),
        message: stated_over(
            violations,
            super::input_shape::reading_the_data_endpoint(),
            super::input_shape::reading_a_report_that_states_the_value(),
        ),
    })
}

/// Whether the frontend serving the operation that reads `input_shape_name` states
/// the value it rejected in a constraint-violation report.
///
/// Two of this service's frontends do: the DATA endpoint, and the one the model binds
/// under a dated path. The classification is the model's own
/// ([`super::endpoints`]), so this is keyed to no operation, member or value.
#[must_use]
pub fn states_the_rejected_value(input_shape_name: &str) -> bool {
    super::endpoints::serves_the_data_endpoint(input_shape_name)
        || super::endpoints::served_under_a_dated_path(input_shape_name)
}

/// AWS's constraint-violation report over `violations`, in the dialect of the
/// frontend that answered: the shared home's envelope and clauses over the
/// violations [`restated`] states, with the value stated where the frontend that
/// answered states one ([`states_the_rejected_value`]) and withheld where it does
/// not, and the expression published as that frontend publishes one.
///
/// The ONE place this service renders that report, so a refusal the boundary built
/// and one an operation states about a bound of its own
/// ([`above_documented_maximum`]) cannot word the same broken bound two ways.
fn stated_over(violations: &[Violation], data_endpoint: bool, states_the_value: bool) -> String {
    aws_validation_refusal_over_collections_stating_quoting_withholding_violations(
        &Refusal::Invalid(restated(violations)),
        |regex| published_expression_at(data_endpoint, regex),
        |_| None,
        |violation| !states_the_value || summarised_by_the_walk(violation),
        super::input_shape::element_set,
        |_| None,
    )
    .map_or_else(
        || THE_REQUEST_IS_NOT_VALID.to_string(),
        |stated| stated.message,
    )
}

/// Whether the only rendering the constraint walk has for what `violation` rejected
/// is its OWN summary of a value it has no text for — a collection's size, a blob's
/// byte count — rather than anything the request carried.
///
/// A clause of a report that STATES the value states the value the request sent; such
/// a summary is text no caller sent, so the clause states none of it whichever
/// frontend answered. Which renderings are the walk's own is the shared home's
/// reading of them, called rather than restated, so this service cannot disagree with
/// another about what one of them says.
fn summarised_by_the_walk(violation: &Violation) -> bool {
    violation.value.as_deref().is_some_and(|stated| {
        map_entry_count(stated).is_some()
            || list_item_count(stated).is_some()
            || blob_byte_count(stated).is_some()
    })
}

/// The report a value above a maximum the service DOCUMENTS for an input member —
/// one the model's own `@range` does not carry — is refused with.
///
/// A ceiling the model does not declare is no part of the request-validation report
/// the framework's constraint walk produces: nothing refused the value at the
/// boundary, so what answers is the SERVICE's own statement about a parameter it
/// accepted and then found over the limit it applies to it. WHICH of its two reports
/// states it is decided by where the model has the request CARRY that member, read
/// off the input shape being refused ([`carried_in_the_query_string`]):
///
/// * a member bound to the URI's QUERY STRING is parsed by the frontend that reads
///   the URI, and that frontend holds the value to the ceiling as though the model
///   declared it — so the refusal is AWS's own constraint-violation report, the same
///   one a bound the model DOES declare produces: the counted envelope, the value it
///   rejected quoted at the member, and the framework's own `Member must have value
///   less than or equal to <ceiling>` requirement. Recorded behaviour, for the
///   `maxResults` of a single-property read.
/// * a member carried in the request BODY reaches the operation without that
///   frontend reading it, and the refusal is this service's own single-parameter
///   sentence: the parameter it is about and the limit it may not exceed, and nothing
///   of the value that broke it, since the sentence states the requirement rather
///   than reporting the request back. The limit is written as the DECIMAL such a
///   constraint carries rather than as the integer the member is modelled with: the
///   recorded refusal of a `BatchGetAssetPropertyValueHistory` whose `maxResults` was
///   one past its documented ceiling of twenty thousand states that limit as
///   `20000.0`. Neither the model nor the operation's documentation records the
///   sentence or that rendering, so both are recorded behaviour; what a client can
///   rely on is the parameter it names and the limit it states.
///
/// Called by each read that documents a ceiling of its own, with the input shape the
/// request was read against, the member the ceiling is about, that member's ceiling
/// and the value the request sent — so no operation picks a template and the reads
/// cannot word one refusal several ways.
#[must_use]
pub fn above_documented_maximum(
    input_schema: &Schema,
    member: &str,
    maximum: i32,
    submitted: i32,
) -> String {
    if carried_in_the_query_string(input_schema, member) {
        let input_shape_name = input_schema.shape_id().shape_name();
        return stated_over(
            &[Violation {
                path: member.to_string(),
                kind: ViolationKind::MaxValue(maximum.to_string()),
                value: Some(submitted.to_string()),
                sensitive: false,
            }],
            super::endpoints::serves_the_data_endpoint(input_shape_name),
            states_the_rejected_value(input_shape_name),
        );
    }
    let limit = f64::from(maximum);
    format!("Input parameter {member} failed to satisfy constraint: Must be at most {limit:.1}.")
}

/// Whether `input_schema` has the request carry `member` in the URI's QUERY STRING
/// rather than in its body, which is what names the frontend that read the value.
///
/// Read off the member schemas of the shape being refused, so it holds for every
/// member of every operation and is keyed to no operation, member or value.
fn carried_in_the_query_string(input_schema: &Schema, member: &str) -> bool {
    input_schema
        .members()
        .iter()
        .any(|declared| declared.member_name() == Some(member) && declared.http_query().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// One violation of `kind` at `path`, for the value a request sent.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: an expression is quoted as the service publishes it — the `CustomID`
    /// reference less the anchor that closes it, the `ClientToken` expression less
    /// the pair that wraps it, every other expression of this model as the model
    /// declares it.
    #[test]
    fn an_expression_is_quoted_as_the_service_publishes_it() {
        let custom_id = crate::state::CUSTOM_ID_PATTERN;
        let rows: [(&str, &str, String); 5] = [
            (
                "the CustomID reference",
                custom_id,
                custom_id
                    .strip_suffix('$')
                    .expect("the declared expression closes with an anchor")
                    .to_string(),
            ),
            (
                "a client token",
                CLIENT_TOKEN_PATTERN,
                r"\S{36,64}".to_string(),
            ),
            (
                "an asset-model version filter",
                "^(LATEST|ACTIVE)$",
                "^(LATEST|ACTIVE)$".to_string(),
            ),
            (
                "a version number",
                r"^(0|([1-9]{1}\d*))$",
                r"^(0|([1-9]{1}\d*))$".to_string(),
            ),
            ("an expression with no anchors", "[a-z]+", "[a-z]+".to_string()),
        ];
        for (case, declared, expected) in rows {
            let actual = published_expression(declared);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The message this service states for `violations`, with nothing recorded about
    /// the input shape being read — so the dialect is the control plane's, which is
    /// what every row below is about.
    fn stated(violations: Vec<Violation>) -> String {
        super::super::input_shape::forget();
        refused(&Refusal::Invalid(violations))
            .expect("a constraint refusal is this service's to word")
            .message
    }

    /// The message this service states for `violations` with the input shape
    /// `input_schema` being read, which is what names the endpoint that answered.
    fn stated_reading(input_schema: &::aws_smithy_schema::Schema, violations: Vec<Violation>) -> String {
        super::super::input_shape::reading_input(input_schema);
        refused(&Refusal::Invalid(violations))
            .expect("a constraint refusal is this service's to word")
            .message
    }

    /// RULE: the DATA endpoint states the value it rejected and quotes the member's
    /// expression without the pair of anchors the model wraps it in, while every
    /// other endpoint states neither — the one difference between the frontends'
    /// reports.
    ///
    /// Driven over the real input shapes of one operation per endpoint
    /// (`smithy_query(query="operation", operation="GetAssetPropertyAggregates")` —
    /// hosted on `data.`, `resolution` carrying `@pattern ^1m|15m|1h|1d$` — and
    /// `DescribeAssetModel`, hosted on `api.`, `assetModelVersion` carrying
    /// `^(LATEST|ACTIVE)$`), so which dialect answers is the model's classification
    /// rather than anything written here.
    #[test]
    fn the_endpoint_that_answered_decides_the_dialect() {
        let data = stated_reading(
            crate::ops::types::GET_ASSET_PROPERTY_AGGREGATES_INPUT_SCHEMA,
            vec![violation(
                "resolution",
                ViolationKind::Pattern("^1m|15m|1h|1d$".to_string()),
                Some("2d"),
            )],
        );
        let expected = "1 validation error detected: Value '2d' at 'resolution' failed to \
                        satisfy constraint: Member must satisfy regular expression pattern: \
                        1m|15m|1h|1d";
        assert_eq!(
            data, expected,
            "the data endpoint: expected {expected:?}, got {data:?}"
        );

        let control = stated_reading(
            crate::ops::types::DESCRIBE_ASSET_MODEL_INPUT_SCHEMA,
            vec![violation(
                "assetModelVersion",
                ViolationKind::Pattern("^(LATEST|ACTIVE)$".to_string()),
                Some("active"),
            )],
        );
        let expected = "1 validation error detected: Value at 'assetModelVersion' failed to \
                        satisfy constraint: Member must satisfy regular expression pattern: \
                        ^(LATEST|ACTIVE)$";
        assert_eq!(
            control, expected,
            "the control plane: expected {expected:?}, got {control:?}"
        );
    }

    /// RULE: the frontend the model binds under a DATED path states the value it
    /// rejected, as the data endpoint does, while a path that opens with a resource
    /// name withholds it — whatever the requirement's class.
    ///
    /// Driven over the real input shapes of operations the model binds both ways
    /// (`smithy_query(query="operation", operation="ListGateways")` — `/20200301/…`,
    /// `maxResults` carrying `@range min 1 max 250` — and `ListAssetModels`, bound to
    /// `/asset-models` with the same `MaxResults` member), so which dialect answers is
    /// the model's own binding rather than anything written here.
    #[test]
    fn a_dated_path_states_the_value_it_rejected() {
        // (case, the input shape read, the violation, the report)
        let rows: [(&str, &::aws_smithy_schema::Schema, Violation, &str); 5] = [
            (
                "a page size past the modelled ceiling on a dated path",
                crate::ops::types::LIST_GATEWAYS_INPUT_SCHEMA,
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("250".to_string()),
                    Some("251"),
                ),
                "1 validation error detected: Value '251' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 250",
            ),
            (
                "a page size under the modelled floor on a dated path",
                crate::ops::types::LIST_GATEWAYS_INPUT_SCHEMA,
                violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_string()),
                    Some("0"),
                ),
                "1 validation error detected: Value '0' at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1",
            ),
            (
                "a name too long for its bound on a dated path",
                crate::ops::types::CREATE_GATEWAY_INPUT_SCHEMA,
                violation(
                    "gatewayName",
                    ViolationKind::MaxLength(256),
                    Some("a gateway named at length"),
                ),
                "1 validation error detected: Value 'a gateway named at length' at 'gatewayName' \
                 failed to satisfy constraint: Member must have length less than or equal to 256",
            ),
            (
                "the same ceiling on a path that opens with a resource name",
                crate::ops::types::LIST_ASSET_MODELS_INPUT_SCHEMA,
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("250".to_string()),
                    Some("251"),
                ),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 250",
            ),
            (
                "the same floor on a path that opens with a resource name",
                crate::ops::types::LIST_ASSET_MODELS_INPUT_SCHEMA,
                violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_string()),
                    Some("0"),
                ),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1",
            ),
        ];
        for (case, input_schema, broken, expected) in rows {
            let actual = stated_reading(input_schema, vec![broken]);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a clause states the value the REQUEST carried, so a value the walk has
    /// only its own summary for — a collection's size, a blob's byte count — is
    /// stated by neither frontend, however the frontend treats a value it does have.
    ///
    /// Driven over the `tags` map every create of this model carries
    /// (`smithy_query(query="shape", shape="TagMap")`, `@length min 1 max 50`), on a
    /// dated path and on one that opens with a resource name.
    #[test]
    fn a_summary_the_walk_wrote_itself_is_no_value_to_state() {
        // (case, the input shape read, the value the walk rendered)
        let rows: [(&str, &::aws_smithy_schema::Schema, &str); 4] = [
            (
                "a map over its maximum on a dated path",
                crate::ops::types::CREATE_GATEWAY_INPUT_SCHEMA,
                "51 entries",
            ),
            (
                "a map over its maximum on a path that opens with a resource name",
                crate::ops::types::CREATE_ASSET_MODEL_INPUT_SCHEMA,
                "51 entries",
            ),
            (
                "a list over its maximum on a dated path",
                crate::ops::types::CREATE_GATEWAY_INPUT_SCHEMA,
                "51 items",
            ),
            (
                "a blob over its maximum on a dated path",
                crate::ops::types::CREATE_GATEWAY_INPUT_SCHEMA,
                "4096 bytes",
            ),
        ];
        let expected = "1 validation error detected: Value at 'tags' failed to satisfy \
                        constraint: Member must have length less than or equal to 50";
        for (case, input_schema, rendered) in rows {
            let actual = stated_reading(
                input_schema,
                vec![violation("tags", ViolationKind::MaxLength(50), Some(rendered))],
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a clause states the member and the requirement and no value — not the
    /// value a present member sent, and not the `null` written for a member that was
    /// not there at all — whatever the requirement's class. The branch no input shape
    /// of this model can reach through a request — a `@sensitive` member's withheld
    /// value — is pinned here beside the ones it can.
    #[test]
    fn a_clause_states_the_requirement_and_no_value() {
        let rows: [(&str, Violation, &str); 4] = [
            (
                "a broken length minimum",
                violation("hierarchyId", ViolationKind::MinLength(13), Some("Turbines")),
                "1 validation error detected: Value at 'hierarchyId' failed to satisfy \
                 constraint: Member must have length greater than or equal to 13",
            ),
            (
                "a broken range minimum",
                violation("maxResults", ViolationKind::MinValue("1".to_string()), Some("0")),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1",
            ),
            (
                "an absent required member",
                violation("assetModelName", ViolationKind::MissingRequiredMember, None),
                "1 validation error detected: Value at 'assetModelName' failed to satisfy \
                 constraint: Member must not be null",
            ),
            (
                "a withheld value",
                Violation {
                    sensitive: true,
                    ..violation("clientToken", ViolationKind::MinLength(36), None)
                },
                "1 validation error detected: Value at 'clientToken' failed to satisfy \
                 constraint: Member must have length greater than or equal to 36",
            ),
        ];
        for (case, broken, expected) in rows {
            let actual = stated(vec![broken]);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the report counts its clauses, and a member that broke several of its
    /// requirements states them in the order its SHAPE states them — the length FLOOR it
    /// fell under first, then the expression, then every other requirement, except for the
    /// shapes whose refusals state that expression first
    /// ([`PATTERN_FIRST_EXPRESSIONS`]).
    #[test]
    fn the_report_counts_its_clauses_and_states_each_shapes_own_order() {
        // A `CustomID` reference, the one shape that states its expression first.
        let custom_id = crate::state::CUSTOM_ID_PATTERN;
        let floor = violation("hierarchyId", ViolationKind::MinLength(13), Some("Turbines"));
        let expression = violation(
            "hierarchyId",
            ViolationKind::Pattern(custom_id.to_string()),
            Some("Turbines"),
        );
        let ceiling = violation(
            "hierarchyId",
            ViolationKind::MaxLength(139),
            Some("Turbines"),
        );
        // A client token and a modelled `ID`, two shapes that state their floor first.
        let token_floor = violation("clientToken", ViolationKind::MinLength(36), Some("short"));
        let token_expression = violation(
            "clientToken",
            ViolationKind::Pattern(CLIENT_TOKEN_PATTERN.to_string()),
            Some("short"),
        );
        let id_floor = violation("datasetId", ViolationKind::MinLength(36), Some("short"));
        let id_expression = violation(
            "datasetId",
            ViolationKind::Pattern(crate::state::ID_PATTERN.to_string()),
            Some("short"),
        );
        // The clauses each member earns, so the rows below state only their ORDER. Each
        // expression is quoted as the answering endpoint publishes it, which
        // `an_expression_is_quoted_as_the_endpoint_publishes_it` pins on its own.
        let requirement = |member: &str, requirement: &str| {
            format!("Value at '{member}' failed to satisfy constraint: {requirement}")
        };
        let hierarchy_floor =
            requirement("hierarchyId", "Member must have length greater than or equal to 13");
        let hierarchy_expression = requirement(
            "hierarchyId",
            &format!(
                "Member must satisfy regular expression pattern: {}",
                published_expression(custom_id)
            ),
        );
        let hierarchy_ceiling =
            requirement("hierarchyId", "Member must have length less than or equal to 139");
        let token_floor_clause =
            requirement("clientToken", "Member must have length greater than or equal to 36");
        let token_expression_clause = requirement(
            "clientToken",
            &format!(
                "Member must satisfy regular expression pattern: {}",
                published_expression(CLIENT_TOKEN_PATTERN)
            ),
        );
        let id_floor_clause =
            requirement("datasetId", "Member must have length greater than or equal to 36");
        let id_expression_clause = requirement(
            "datasetId",
            &format!(
                "Member must satisfy regular expression pattern: {}",
                published_expression(crate::state::ID_PATTERN)
            ),
        );
        // (case, the violations the walk found, the clauses the report states in order)
        // — the walk's own order is varied between the rows, so the order stated is the
        // shape's and not the order the clauses arrived in.
        let rows: Vec<(&str, Vec<Violation>, Vec<&String>)> = vec![
            (
                "a CustomID reference whose floor the walk reported last",
                vec![expression.clone(), floor.clone()],
                vec![&hierarchy_expression, &hierarchy_floor],
            ),
            (
                "a CustomID reference whose floor the walk reported first",
                vec![floor.clone(), expression.clone()],
                vec![&hierarchy_expression, &hierarchy_floor],
            ),
            (
                "a bound that is no floor, which that expression precedes",
                vec![ceiling, expression.clone()],
                vec![&hierarchy_expression, &hierarchy_ceiling],
            ),
            (
                // The expression is published without either anchor for this shape, which
                // changes the clause and not the order.
                "the client token, whose shape states its floor first",
                vec![token_expression.clone(), token_floor.clone()],
                vec![&token_floor_clause, &token_expression_clause],
            ),
            (
                // The modelled id shares the UUID branch of the CustomID expression and
                // still states its floor first, so the order follows the SHAPE rather
                // than the text its expression opens with.
                "the modelled id, whose shape states its floor first",
                vec![id_expression.clone(), id_floor.clone()],
                vec![&id_floor_clause, &id_expression_clause],
            ),
            (
                // Three members in one report: each states its own shape's order, and the
                // members keep the order the walk found them in.
                "three members, each with its own order",
                vec![
                    token_floor,
                    token_expression,
                    floor,
                    expression,
                    id_expression,
                    id_floor,
                ],
                vec![
                    &token_floor_clause,
                    &token_expression_clause,
                    &hierarchy_expression,
                    &hierarchy_floor,
                    &id_floor_clause,
                    &id_expression_clause,
                ],
            ),
        ];
        for (case, broken, clauses) in rows {
            let stated_clauses: Vec<String> =
                clauses.iter().map(|clause| (*clause).clone()).collect();
            let expected = format!(
                "{} validation errors detected: {}",
                stated_clauses.len(),
                stated_clauses.join("; ")
            );
            let actual = stated(broken);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an enumerated type's value set is listed in the order the set's own hash
    /// table is walked, not the order the model declares it in. Driven over
    /// `PropertyDataType` as the model declares it
    /// (`smithy_query(query="shape", shape="PropertyDataType")`).
    #[test]
    fn an_enumerated_value_set_is_listed_in_the_order_the_service_lists_it() {
        let declared = [
            "STRING",
            "INTEGER",
            "DOUBLE",
            "BOOLEAN",
            "STRUCT",
            "VIDEO",
            "ANNOTATION",
            "JSON",
        ]
        .iter()
        .map(|value| (*value).to_string())
        .collect();
        let actual = stated(vec![violation(
            "assetModelProperties.1.member.dataType",
            ViolationKind::EnumValue(declared),
            Some("double"),
        )]);
        let expected = "1 validation error detected: Value at \
                        'assetModelProperties.1.member.dataType' failed to satisfy constraint: \
                        Member must satisfy enum value set: [JSON, BOOLEAN, ANNOTATION, DOUBLE, \
                        STRING, STRUCT, VIDEO, INTEGER]";
        assert_eq!(
            actual, expected,
            "expected {expected:?}, got {actual:?}"
        );
    }

    /// An authentication refusal is not this service's to word.
    #[test]
    fn only_a_constraint_refusal_is_restated() {
        assert!(
            refused(&Refusal::Unauthenticated).is_none(),
            "an authentication refusal keeps the framework's wording"
        );
    }

    /// RULE: a value above a ceiling the SERVICE documents for a member is reported
    /// by whichever frontend read that member — a member the model binds to the URI's
    /// QUERY STRING in AWS's own constraint-violation report, counted and quoting the
    /// value it rejected beside the `Member must have value less than or equal to`
    /// bound, and a member carried in the request BODY in this service's
    /// single-parameter sentence, which states the limit as a decimal and nothing of
    /// the value.
    ///
    /// Driven over the input shapes of the reads that document a `maxResults` ceiling
    /// and over a listing of the control plane, where the same query binding is read
    /// by a frontend that withholds the value — so no row passes by matching one
    /// template, one endpoint or one ceiling. Source for each binding: the
    /// operation's own `maxResults` member
    /// (`smithy_query(query="operation", operation="GetAssetPropertyAggregates")` and
    /// the others), whose `@range` carries only a minimum.
    #[test]
    fn a_documented_ceiling_is_reported_by_the_frontend_that_read_the_member() {
        // (case, the input shape read, the ceiling, the value sent, the report)
        let rows: [(&str, &::aws_smithy_schema::Schema, i32, i32, &str); 6] = [
            (
                "a query-bound page size of the single aggregates read",
                crate::ops::types::GET_ASSET_PROPERTY_AGGREGATES_INPUT_SCHEMA,
                2_500,
                2_501,
                "1 validation error detected: Value '2501' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 2500",
            ),
            (
                "a query-bound page size far past the ceiling",
                crate::ops::types::GET_ASSET_PROPERTY_AGGREGATES_INPUT_SCHEMA,
                2_500,
                i32::MAX,
                "1 validation error detected: Value '2147483647' at 'maxResults' failed to \
                 satisfy constraint: Member must have value less than or equal to 2500",
            ),
            (
                "a query-bound page size of the single history read",
                crate::ops::types::GET_ASSET_PROPERTY_VALUE_HISTORY_INPUT_SCHEMA,
                20_000,
                20_001,
                "1 validation error detected: Value '20001' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 20000",
            ),
            (
                "a query-bound page size a frontend that withholds the value read",
                crate::ops::types::LIST_ASSETS_INPUT_SCHEMA,
                250,
                251,
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 250",
            ),
            (
                "a body-borne page size of the batch aggregates read",
                crate::ops::types::BATCH_GET_ASSET_PROPERTY_AGGREGATES_INPUT_SCHEMA,
                4_000,
                4_001,
                "Input parameter maxResults failed to satisfy constraint: Must be at most \
                 4000.0.",
            ),
            (
                "a body-borne page size of the query reader",
                crate::ops::types::EXECUTE_QUERY_INPUT_SCHEMA,
                20_000,
                20_001,
                "Input parameter maxResults failed to satisfy constraint: Must be at most \
                 20000.0.",
            ),
        ];
        for (case, input_schema, maximum, submitted, expected) in rows {
            super::super::input_shape::reading_input(input_schema);
            let actual = above_documented_maximum(
                input_schema,
                crate::state::MAX_RESULTS_PARAMETER,
                maximum,
                submitted,
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
