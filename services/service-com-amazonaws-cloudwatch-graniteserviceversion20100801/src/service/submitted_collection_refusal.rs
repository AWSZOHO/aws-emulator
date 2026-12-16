// SPDX-License-Identifier: CC0-1.0

//! How this service states the VALUE half of a boundary refusal's clause — the value the
//! REQUEST carried — on the operations served through [`StatingTheSubmittedValue`].
//!
//! Which CLASS a boundary refusal carries is a property of the OPERATION — the rule the rest of
//! [`super`] words its refusals by. An operation recorded answering one of this service's
//! parameter faults answers THAT, naming the collection and the cap it broke
//! (`super::collection_cap_refusal`); every other operation keeps the class of the
//! request-validation layer in front of the service
//! (`super::query_compatible_errors::VALIDATION`) — the class the framework's own constraint
//! walk already answers, and the one a handler-side precondition of this service is refused
//! under (`crate::scaffolded::Scaffolded::validation_error`) — so a client branches on one class
//! whichever layer refused its request. What a model DECLARES does not decide it: the
//! anomaly-detector listing declares the parameter faults and is recorded answering the
//! request-validation class for its id list, so it is one of the operations mounted with this
//! wrapper.
//!
//! What this layer adds to that class is the one half neither the framework nor the refusal seam
//! can state, because only the request holds it. Three kinds of clause need it, and all three
//! are the same defect — a clause quoting text no caller sent:
//!
//! * a SCALAR value longer than the framework's own echo ceiling. The framework's constraint
//!   walk stores a byte-bounded prefix plus `... [<n> bytes]` on the violation
//!   (`vendor/smithy-schema-server/src/constraints.rs`), while an AWS constraint clause quotes
//!   the value the request carried HOWEVER LONG it was — the message is the only place the
//!   rejected value is reported back, so a caller that logs or re-parses it to repair its input
//!   has to see its own bytes. The whole value is read back out of the request and restored by
//!   the one shared rule for it
//!   (`service_common::validation_message::quoting_the_whole_submitted_value`).
//! * a COLLECTION whose own `@length` was broken. The walk length-checks a collection AT THE
//!   MEMBER and has no rendering for a list or a map, so it stores its own summary of one
//!   (`<n> items`): text no caller sent and none can repair against, where AWS quotes the
//!   collection the request carried
//!   (`service_common::validation_message::quoting_the_submitted_collection`).
//! * a constraint one of a collection's ELEMENTS broke. The framework checks an element's own
//!   shape per element and reports it AT that element (`<collection>.<position>.member`) with
//!   the one constraint that failed, where AWS reports it at the COLLECTION member, quotes the
//!   collection that member held and names the element shape's WHOLE declared set — so two
//!   offending elements, and two constraints of one element, are ONE validation error about one
//!   member, and a caller is told every rule the element has to satisfy rather than the first
//!   one it broke. Both halves are the shared renderer's
//!   (`service_common::validation_message::aws_validation_refusal_over_elements_stating`, which
//!   owns the grouping, and `element_set_requirement`, which owns the sentence around the set);
//!   what is this service's is the DIALECT a requirement is stated in — the value set it
//!   publishes for an enumerated element shape (`super::published_enum_values`) and the
//!   expression it quotes for a `@pattern` (`super::published_pattern`).
//!
//! The collection a clause quotes and the value a scalar clause quotes both come from the one
//! shared collector that renders a submitted value
//! (`service_common::validation::refusing_violations_with_mapped_echoes`, which owns every bound
//! on what one clause may quote). Only that half is this layer's: the envelope, the clauses, the
//! requirements and the member paths are the shared renderer's and the framework's, so this and
//! the walk behind it cannot drift.
//!
//! WHICH wording the restored clauses are then stated in is still the OPERATION's: the chain that
//! operation words a boundary refusal with is asked first, over the SAME restored violations, so
//! a refusal that belongs to one of this service's own parameter faults keeps that class and that
//! sentence and only its quoted value changes; everything it words nothing for keeps the
//! request-validation class above. For most operations that chain is the service-wide one
//! (`super::the_service_wide_wording`); an operation whose own refusals are recorded as the
//! REQUEST-VALIDATION layer's alone is mounted with a narrower one
//! ([`StatingTheSubmittedValue::judged_by_the_request_validation_layer`]) and is answered here for
//! every clause, because the sequence behind this layer would reach the service-wide chain and
//! reword what that layer simply states. A clause GROUPED at
//! a collection member is the one case decided here rather than there, because no per-violation
//! seam can group clauses.
//!
//! The clause needs the REQUEST, and `Service::override_refusal` is handed the violations alone
//! — so the wording lives in a wrapper round the operation, the one place the request is still
//! in hand. It holds for every collection and every value of every operation it is mounted on,
//! at any depth: the alarm names a mute rule targets, the ids an anomaly-detector read narrows
//! by and the metric names a resource metrics configuration selects are the recorded collection
//! cases, and the actions an alarm writer takes, the names an alarm read or a state switch lists
//! and the dimensions a metric's alarms are looked up by are the same rule; the ARN a tagging
//! call addresses a resource by, the description an alarm is written with and the identifier a
//! dataset call names are the recorded whole-value cases, and every other value of those
//! operations is the same rule.

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{Violation, ViolationKind};
use service_common::validation::SubmittedEcho;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Refused, Service,
};
use std::collections::HashMap;

/// One modelled operation, served so that a boundary refusal of it quotes the value the request
/// carried, in the class and the words AWS refuses one with ([the module docs](self)).
///
/// Nothing else is re-implemented: a request this layer has no wording for is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle -> serialize
/// and every modelled error, and the violations it reads come from the framework's OWN
/// deserializer and constraint walk over the same input schema, so this and the walk behind it
/// cannot find a different set. The cost is DELIBERATE: such a request is read twice, because
/// the framework hands no already-built input to an operation.
pub struct StatingTheSubmittedValue<O> {
    operation: O,
    /// Which of this service's OWN sentences this operation states, asked over the restored
    /// violations: the whole chain (`super::the_service_wide_wording`) for an operation whose
    /// refusals are recorded naming one of them, and a narrower one for an operation whose
    /// refusals are the request-validation layer's.
    wording: fn(&Refusal) -> Option<Refused>,
    /// Whether a refusal `wording` states nothing for is worded HERE rather than left to the
    /// sequence behind this layer. An operation whose refusals are the request-validation
    /// layer's has to be answered here: the chain behind this layer words sentences of this
    /// service's own for classes that layer simply states a clause for.
    states_every_clause: bool,
}

impl<O> StatingTheSubmittedValue<O> {
    /// Wrap the operation, already constructed from the shared engine: a refusal of it is
    /// worded by the chain this service words one by, and one that chain words nothing for is
    /// left to the sequence behind this layer.
    pub fn new(operation: O) -> Self {
        Self {
            operation,
            wording: super::the_service_wide_wording,
            states_every_clause: false,
        }
    }

    /// The same, for an operation whose own refusals are recorded as the REQUEST-VALIDATION
    /// layer's: every requirement the submitted value broke is stated in that layer's clause,
    /// and only the sentences `wording` still words are this service's own.
    pub fn judged_by_the_request_validation_layer(
        operation: O,
        wording: fn(&Refusal) -> Option<Refused>,
    ) -> Self {
        Self {
            operation,
            wording,
            states_every_clause: true,
        }
    }
}

impl<O> ErasedOperation for StatingTheSubmittedValue<O>
where
    O: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            // The protocol is read, used and dropped inside this one statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`. It is the protocol THIS REQUEST is
            // served in (`super::request_protocol`), so a query-protocol call is read here
            // exactly as it is in the framework's own sequence.
            let refused = {
                let protocol = svc.definition().wire_protocol(req).protocol();
                let (refusing, lists) =
                    service_common::validation::refusing_violations_with_mapped_echoes::<O>(
                        protocol, req,
                    );
                submitted_value_refusal(
                    &refusing,
                    &lists,
                    O::INPUT_SCHEMA,
                    self.wording,
                    self.states_every_clause,
                )
                .and_then(|refused| super::refusal_response(protocol, &refused))
            };
            match refused {
                Some(response) => response,
                None => self.operation.run(svc, req, ctx).await,
            }
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The wrapped operation's own modelled surface, so this wrapper can itself be wrapped by a
/// layer that reads the request into the operation's input shape (`super::RefusingAValueFirst`).
///
/// Every item is the wrapped operation's: the shapes, the name, the success status and the
/// handler. Wording a boundary refusal must not change what the operation IS.
impl<O> Operation for StatingTheSubmittedValue<O>
where
    O: Operation,
{
    type Input = O::Input;
    type Output = O::Output;
    type Error = O::Error;

    const NAME: &'static str = O::NAME;
    const INPUT_SCHEMA: &'static Schema = O::INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static Schema = O::OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = O::SUCCESS_STATUS;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        self.operation.handle(input, ctx).await
    }
}

/// The refusal of a request whose values the model does not admit, stated with the VALUE half
/// AWS states — the COLLECTION the request carried where the walk summarised one, and the WHOLE
/// value where the walk elided one — or `None` when neither half differs from the walk's own
/// text, which leaves the request to the sequence behind this layer.
///
/// Every violation this service ENFORCES is stated, with the value half of each clause restored
/// to what the request carried (`lists`, the collections that request held, keyed by the member
/// path the walk reports each at): a request that breaks a collection's maximum and something
/// else is one refusal naming both, which is what the envelope's clause count is for. A
/// constraint this service does not enforce on the wire (`super::is_unenforced_constraint`) is
/// left out of the clauses, so a refusal never states a requirement this service does not apply,
/// and a request whose only violations are those is left to the sequence behind this layer.
///
/// WHICH wording a refusal takes is not decided here: a refusal this service words itself for
/// the class of one of its violations is worded by the chain this OPERATION words one by
/// (`wording`, the service-wide chain for an operation recorded naming one of this service's
/// sentences), over the SAME restored violations, so a value restored here cannot change the
/// class or the sentence a request earns. Only a refusal that chain states nothing for takes the
/// shared renderer's envelope below — except where a COLLECTION is what the clause is about,
/// which is the half this layer owns and the chain cannot state.
///
/// `states_every_clause` is what an operation whose refusals are the request-validation layer's
/// sets: such a request is answered HERE even when the walk's own clauses already quote what the
/// request carried, because the sequence behind this layer would reach the service-wide chain and
/// reword a clause that layer simply states.
fn submitted_value_refusal(
    refusing: &[(Violation, SubmittedEcho)],
    lists: &HashMap<String, String>,
    input_schema: &'static Schema,
    wording: fn(&Refusal) -> Option<Refused>,
    states_every_clause: bool,
) -> Option<Refused> {
    let enforced: Vec<&(Violation, SubmittedEcho)> = refusing
        .iter()
        .filter(|(violation, _)| !super::is_unenforced_constraint(violation))
        .collect();
    let about_a_collection = enforced.iter().any(|(violation, _)| {
        !words_its_own_sentence(violation)
            && (is_collection_maximum(violation) || is_a_stated_element(violation, input_schema))
    });
    let restored: Vec<Violation> = enforced
        .iter()
        .map(|(violation, echo)| as_the_request_carried_it(violation, echo))
        .collect();
    // A request whose clauses the framework already quotes as AWS quotes them needs nothing from
    // this layer: it is left to the sequence behind it, which is where every ordinary refusal of
    // this service is worded.
    let restored_a_value = enforced
        .iter()
        .zip(&restored)
        .any(|((violation, _), stated)| stated.value != violation.value);
    if !about_a_collection && !restored_a_value && !states_every_clause {
        return None;
    }
    let stated = Refusal::Invalid(restored);
    if !about_a_collection {
        if let Some(reworded) = wording(&stated) {
            return Some(reworded);
        }
    }
    // The whole envelope, the grouping and every clause are the shared renderer's; only the
    // CLASS, the quoted value and the requirement set an element clause states are this
    // layer's. The `@pattern` rendering is the one dialect this service states a pattern
    // requirement in, whichever layer refused the request (`super::unanchored_pattern_refusal`).
    let message = service_common::validation_message::aws_validation_refusal_over_elements_stating(
        &stated,
        super::published_pattern::quoted_pattern,
        |collection| lists.get(collection).cloned(),
        |collection| element_set_requirement(collection, input_schema),
    )?
    .message;
    Some(Refused {
        code: super::query_compatible_errors::VALIDATION.shape_name.to_string(),
        message,
    })
}

/// `violation` with the value half of its clause stated as the REQUEST carried it: the
/// collection where the walk summarised one, and the whole value where the walk elided one — and
/// with an enumerated type's value set stated as this service enumerates one
/// (`super::in_the_published_value_set`), which is the dialect every clause of this service states
/// such a requirement in, whichever layer worded the refusal.
///
/// Both restorations are the shared rules' ([the module docs](self)); applied in that order
/// because they answer different renderings of the walk's and neither can undo the other — a
/// summary is not an elision of the submitted collection, and an elided scalar has no summary.
/// A violation whose stored value is already the caller's own bytes is returned unchanged,
/// which is what makes the restoration detectable by the caller above.
///
/// A value the walk WITHHELD is left withheld: a member the model marks `@sensitive` is one
/// this service never puts on the wire, so its clause states the member and the requirement and
/// no value at all — which is what the walk already wrote, and restoring it would disclose.
fn as_the_request_carried_it(violation: &Violation, echo: &SubmittedEcho) -> Violation {
    let quoting_the_collection = service_common::validation_message::quoting_the_submitted_collection(
        super::in_the_published_value_set(violation),
        echo.clone(),
    );
    if quoting_the_collection.sensitive {
        return quoting_the_collection;
    }
    service_common::validation_message::quoting_the_whole_submitted_value(
        quoting_the_collection,
        echo,
    )
}

/// Whether `violation` is an ELEMENT of a collection this layer states the element shape's set
/// at ([`element_set_requirement`]).
///
/// A violation this service refuses with a sentence OF ITS OWN is never one
/// ([`words_its_own_sentence`]): that sentence is not a constraint clause, so there is no clause
/// to group and nothing for a nested requirement set to sit inside.
fn is_a_stated_element(violation: &Violation, input_schema: &'static Schema) -> bool {
    if words_its_own_sentence(violation) {
        return false;
    }
    service_common::validation::list_of_element(&violation.path)
        .is_some_and(|collection| element_set_requirement(collection, input_schema).is_some())
}

/// Whether this service refuses `violation` with a sentence of its OWN rather than with the
/// constraint clause the request-validation layer in front of it writes — what a request's
/// ALARM-NAME parameter broke: the one length an alarm's name may carry, whether the name arrived
/// as a member of its own or as an element of the list of them, and how many alarms one call may
/// act on (`super::the_alarm_parameter_wording`).
///
/// Asked of the chain that words such a refusal rather than restated here, so the one place that
/// decides which violations this service words itself stays the one place. A violation it covers
/// is left out of the GROUPING above as well as of the clauses: that sentence is not a constraint
/// clause, so there is nothing to group and no collection for a clause to quote. Only those fixed
/// sentences are asked: every other wording this service states IS a constraint clause, so a
/// violation it covers still groups at the collection member it belongs to.
fn words_its_own_sentence(violation: &Violation) -> bool {
    super::the_alarm_parameter_wording(&Refusal::Invalid(vec![violation.clone()])).is_some()
}

/// The requirement a clause states at the collection member `collection` for a constraint one
/// of its ELEMENTS broke, or `None` when the model declares no constraint set for that
/// collection's elements.
///
/// The set is the one the ELEMENT SHAPE declares, read off the model
/// ([`declared_element_constraints`]) — the whole set, not just the constraint that happened to
/// fail, which is what lets a caller repair the request — and every sentence in it is the
/// framework's own (`service_common::validation_message::requirement`), nested by the shared rule
/// for it. What is this service's is the DIALECT each is stated in: an ENUMERATED element shape's
/// values as this service enumerates a value set (`super::published_enum_values`), and a
/// `@pattern` as the expression this service quotes for one
/// (`super::published_pattern::quoted_pattern`).
///
/// Keyed on the MODEL declaring a constraint set for the element shape and nothing else, so it
/// holds for every such collection of every operation mounted with the wrapper above, at any
/// depth: the kinds of alarm an alarm read is narrowed by, the ids an anomaly-detector read
/// narrows by, the metric names a resource metrics configuration selects and the alarms a mute
/// rule targets are the recorded cases.
fn element_set_requirement(collection: &str, input_schema: &'static Schema) -> Option<String> {
    let declared = declared_element_constraints(collection, input_schema)?;
    let mut requirements: Vec<String> = declared.into_iter().map(stated_requirement).collect();
    if reached_through_a_structure_member(collection) {
        requirements.push(stated_requirement(ViolationKind::MissingRequiredMember));
    }
    Some(service_common::validation_message::element_set_requirement(
        &requirements,
    ))
}

/// Whether the collection member `collection` is one the request reaches through a STRUCTURE
/// MEMBER of the operation's input — a member of a structure that member carries, at any depth.
///
/// A clause stated at such a collection carries ONE requirement more than the element shape's own
/// set: that the member must not be null. The member is judged where the structure around it is,
/// so what the clause states is every requirement that position has to satisfy — the element
/// shape's, and the member's own presence. A collection at the TOP of an input is not one: a
/// parameter of the request the caller did not supply is answered by this service's own
/// missing-parameter sentence (`crate::state::parameter_required_message`) rather than inside a
/// constraint clause. Neither is a collection reached through a LIST ELEMENT, whose position is
/// one the request chose rather than a member the model names — the recorded clauses at the metric
/// names of a stream filter and of a resource metrics selection state the element set alone.
///
/// Keyed on the SHAPE of the path the validating walk builds: a list element contributes a
/// position and the collection step (`<list>.<position>.member`,
/// `aws_smithy_schema_server::constraints::path`), so a path whose parents are member names alone
/// is one reached through structure members only.
fn reached_through_a_structure_member(collection: &str) -> bool {
    let mut segments = collection.split('.').collect::<Vec<&str>>();
    segments.pop();
    !segments.is_empty()
        && segments
            .iter()
            .all(|segment| !is_a_collection_step(segment) && !is_a_position(segment))
}

/// Whether `segment` is the step the walk writes from a collection into one of its elements.
fn is_a_collection_step(segment: &str) -> bool {
    segment == "member"
}

/// Whether `segment` is an element's POSITION inside a collection rather than a member name.
fn is_a_position(segment: &str) -> bool {
    !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit())
}

/// One constraint of an element shape as a clause of THIS service states it: the framework's own
/// sentence (`service_common::validation_message::requirement`) over the value set and the
/// expression this service publishes for the constraint.
fn stated_requirement(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::EnumValue(values) => service_common::validation_message::requirement(
            ViolationKind::EnumValue(super::published_enum_values(&values)),
        ),
        ViolationKind::Pattern(pattern) => service_common::validation_message::requirement(
            ViolationKind::Pattern(super::published_pattern::quoted_pattern(&pattern)),
        ),
        other => service_common::validation_message::requirement(other),
    }
}

/// Every constraint the ELEMENT shape of the collection member `collection` declares, in the
/// order a clause states them, or `None` when the model declares none.
///
/// Read off the model by the one shared reading of it
/// (`service_common::validation_message::element_constraint_set`), which looks a member up by the
/// path the validating walk reports it at — the member path of a TOP-LEVEL collection of the
/// operation's own input.
///
/// A collection declared by a STRUCTURE the input carries is reached by its own member name
/// instead ([`NESTED_COLLECTION_SHAPES`]): a member schema carries its target shape's
/// name and nothing of that shape's members, so such a collection is not reachable from the input
/// schema at all, and the walk spells its path through the member or the element it sits in
/// (`<structure>.<collection>`, `<list>.<position>.member.<collection>`). The lookup stays the
/// shared one, and it answers
/// `None` where two shapes declare one member name with DIFFERENT sets, so a set a clause states
/// is always one the model really declares for that element.
fn declared_element_constraints(
    collection: &str,
    input_schema: &'static Schema,
) -> Option<Vec<ViolationKind>> {
    if let Some(declared) =
        service_common::validation_message::element_constraint_set(&[input_schema], collection)
    {
        return Some(declared);
    }
    let nested = collection.rsplit('.').next()?;
    service_common::validation_message::element_constraint_set(NESTED_COLLECTION_SHAPES, nested)
}

/// The STRUCTURE shapes this service's operation inputs nest a constrained COLLECTION inside,
/// for the one lookup that cannot go through an operation's own input schema
/// ([`declared_element_constraints`]).
///
/// Three shapes are the whole of that set, each declaring the only collection of constrained
/// scalars reached the way it is reached: `ResourceMetricSelection`, the element shape of the
/// selection list the two resource-metrics writes take; `MetricStreamFilter`, the element shape
/// of the include and exclude filter lists a metric stream is written with, whose metric names
/// target the metric-name shape (`MetricStreamFilterMetricNames`' member targets `MetricName`,
/// `@length 1..255`, `smithy_query(query="shape",shape="MetricStreamFilter,MetricStreamFilterMetricNames")`);
/// and `MuteTargets`, the structure a mute rule's write carries, whose alarm names are the only
/// such collection an input declares inside a STRUCTURE MEMBER
/// (`smithy_query(query="shape",shape="MuteTargets,MuteTargetAlarmNameList")`).
static NESTED_COLLECTION_SHAPES: &[&Schema] = &[
    &crate::ops::types::ResourceMetricSelection::SCHEMA,
    &crate::ops::types::MetricStreamFilter::SCHEMA,
    &crate::ops::types::MuteTargets::SCHEMA,
];

/// Whether `violation` is a COLLECTION carrying more entries than its member's modelled maximum.
///
/// Keyed on the CLASS of violation alone — a maximum length broken by a value the walk rendered
/// as a collection's SIZE, which is a rendering no caller can send for a scalar member
/// (`service_common::validation_message::submitted_collection`, the shared reading of that
/// summary) — so it holds for a list and for a map, at any depth of any operation mounted with
/// the wrapper above.
fn is_collection_maximum(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MaxLength(_))
        && service_common::validation_message::submitted_collection(violation).is_some()
}
