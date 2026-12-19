// SPDX-License-Identifier: CC0-1.0

//! WHEN a thing type may be DELETED, and how a delete that may not happen is refused.
//!
//! `DeleteThingType` is documented with the procedure it enforces: "You cannot delete a
//! thing type if it has things associated with it. To delete a thing type, first mark it as
//! deprecated by calling `DeprecateThingType`, then remove any associated things by calling
//! `UpdateThing` to change the thing type on any associated thing, and finally use
//! `DeleteThingType` to delete the thing type." Each step of it is a precondition on the
//! records the account holds, so each is read here — against the type's own deprecation
//! instant ([`super::RegisteredThingType::deprecation_date`]) and against the things the
//! registry holds — and every one of them is decided BEFORE anything is removed, so a
//! refused delete leaves the type exactly as it was, still (un)deprecated.
//!
//! The deprecation also has to have had TIME to take effect: a type whose deprecation the
//! registry has not settled yet cannot be deleted ([`DEPRECATION_EFFECTIVE_SPAN`]), and the
//! span is measured from the recorded deprecation instant against the clock, so nothing is
//! slept for and a reader of the type observes the same record throughout.
//!
//! Those preconditions are all about a type the registry HOLDS. A name it holds none under
//! is not refused at all: the delete states the END state — the account holds no thing type
//! under that name — so a name that is already absent is a successful no-op
//! ([`ThingTypeDeletion::AlreadyAbsent`]) and a caller may delete the same type twice, or
//! one it never created, without having to tell the two apart.

use std::time::{Duration, SystemTime};

use super::ComAmazonawsIotAwsiotserviceState;

/// How long after a thing type is DEPRECATED the deprecation has taken effect, so the
/// record may leave the registry.
///
/// Becoming deletable is a TRANSITION the clock owes: `DeprecateThingType` answers while the
/// deprecation is still settling, so the delete it enables falls due afterwards rather than
/// at the same instant. This emulator serves such a transition at its OWN span — the one
/// every other owed transition of this service is served at
/// ([`super::thing_registration::REGISTRATION_SPAN`],
/// [`super::topic_rule_destinations::CONFIRMATION_SPAN`], [`super::INDEX_BUILD_SPAN`]) — so
/// the span is never zero, a caller deleting straight after the deprecation still observes
/// the refusal below, and the documented deprecate-then-delete procedure completes in bounded
/// time instead of blocking on minutes of wall clock. The due instant is derived from the
/// recorded deprecation instant against the clock, so nothing is slept for.
pub const DEPRECATION_EFFECTIVE_SPAN: Duration = Duration::from_secs(3);

/// What a delete the registry ACCEPTED did to it: either the record left the registry, or
/// there was no record to remove because the name is already absent.
///
/// Both are the same answer on the wire — the delete succeeded — and the distinction is for
/// the attribution record the handler writes, which states what the call changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThingTypeDeletion {
    /// The record the name addressed left the registry.
    Removed,
    /// `thingTypeName` named no thing type this account holds, so the end state the call
    /// asks for already held and nothing was written.
    AlreadyAbsent,
}

/// Why a thing type cannot be deleted — what
/// [`ComAmazonawsIotAwsiotserviceState::delete_thing_type`] answers instead of removing the
/// record.
///
/// It is the registry's reason, not a wire error: the handler maps it onto the error its own
/// model declares, and the wording lives here so one rule is stated once. Every one of them
/// is about a type the registry HOLDS; a name it holds none under is no refusal
/// ([`ThingTypeDeletion::AlreadyAbsent`]).
#[derive(Debug, Clone)]
pub enum ThingTypeDeletionRefusal {
    /// The type was never deprecated (or its deprecation was undone), so the first step of
    /// the documented procedure has not been taken.
    NotDeprecated(String),
    /// The type IS deprecated, but [`DEPRECATION_EFFECTIVE_SPAN`] has not passed since.
    WithinDeprecationWait(String),
    /// Things in the registry are still associated with the type, so deleting it would
    /// leave those records pointing at a type that does not exist.
    AssociatedThings(String),
}

impl ThingTypeDeletionRefusal {
    /// What the refusal reports, in the wording AWS IoT states each of these in.
    pub fn message(&self) -> String {
        match self {
            Self::NotDeprecated(thing_type_name) => {
                format!("Cannot delete non deprecated thing type {thing_type_name}")
            }
            // AWS IoT words this refusal with a five-minute wait, whatever the registry
            // itself takes to settle the deprecation, so the sentence is its fixed text: the
            // only variable part is the name the request addressed. A caller that waits the
            // five minutes the sentence names always succeeds; one that retries sooner
            // succeeds as soon as the registry has settled ([`DEPRECATION_EFFECTIVE_SPAN`]).
            Self::WithinDeprecationWait(thing_type_name) => format!(
                "Cannot delete thing type : {thing_type_name}. Please wait for 5 minutes \
                 after deprecation and then retry"
            ),
            // The clause states the rule the operation's own documentation states, in the
            // form this family words a refusal about one thing type in: the family noun,
            // the name the request addressed, and what has to change before a retry can
            // succeed. How MANY things are associated is not part of it.
            Self::AssociatedThings(thing_type_name) => format!(
                "Cannot delete thing type : {thing_type_name}. There are things associated \
                 with this thing type"
            ),
        }
    }
}

impl ComAmazonawsIotAwsiotserviceState {
    /// The names of the things whose `thingTypeName` is `thing_type_name`, in registry
    /// order.
    ///
    /// A thing's association with a type is the thing's own
    /// [`super::ThingConfiguration::thing_type_name`], so the association is derived from
    /// the thing records and never recorded beside the type: `CreateThing`, the bulk
    /// provisioning path and `UpdateThing` all write that one member, and this reads it.
    pub fn things_of_thing_type(&self, thing_type_name: &str) -> Vec<String> {
        self.things
            .values()
            .filter(|thing| {
                thing
                    .configuration
                    .thing_type_name
                    .as_deref()
                    .is_some_and(|associated| associated == thing_type_name)
            })
            .map(|thing| thing.thing_name.clone())
            .collect()
    }

    /// Remove the thing type registered as `thing_type_name`, as of `now` — the ONE write
    /// that makes a thing type stop existing.
    ///
    /// Every precondition of the documented procedure is read first, so a refused delete
    /// writes nothing: the type has to have been deprecated, that deprecation has to be at
    /// least [`DEPRECATION_EFFECTIVE_SPAN`] old, and no thing may still be associated with
    /// it. The removal is the record leaving the registry, which is what makes every later
    /// reader of it — the describe path, the listings, and `CreateThing`'s own resolution of
    /// a `thingTypeName` — stop reporting it.
    ///
    /// A name the registry holds no record under is NOT one of those preconditions: the end
    /// state the call asks for already holds, so the delete succeeds having written nothing
    /// ([`ThingTypeDeletion::AlreadyAbsent`]) and the procedure's steps are asked only of a
    /// type that is there to delete.
    pub fn delete_thing_type(
        &mut self,
        thing_type_name: &str,
        now: SystemTime,
    ) -> Result<ThingTypeDeletion, ThingTypeDeletionRefusal> {
        let Some(thing_type) = self.thing_types.get(thing_type_name) else {
            return Ok(ThingTypeDeletion::AlreadyAbsent);
        };
        let Some(deprecated_at) = thing_type.deprecation_date else {
            return Err(ThingTypeDeletionRefusal::NotDeprecated(
                thing_type.thing_type_name.clone(),
            ));
        };
        // The span is read from the recorded instant against the clock the call runs at. A
        // deprecation whose instant is somehow ahead of `now` has not settled either, which
        // is what the `is_ok_and` reading of the elapsed duration says.
        let waited = now
            .duration_since(deprecated_at)
            .is_ok_and(|elapsed| elapsed >= DEPRECATION_EFFECTIVE_SPAN);
        if !waited {
            return Err(ThingTypeDeletionRefusal::WithinDeprecationWait(
                thing_type.thing_type_name.clone(),
            ));
        }
        if !self.things_of_thing_type(thing_type_name).is_empty() {
            return Err(ThingTypeDeletionRefusal::AssociatedThings(
                thing_type.thing_type_name.clone(),
            ));
        }
        self.thing_types.remove(thing_type_name);
        Ok(ThingTypeDeletion::Removed)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::{Duration, SystemTime};

    use super::{ThingTypeDeletion, ThingTypeDeletionRefusal, DEPRECATION_EFFECTIVE_SPAN};
    use crate::state::{
        ComAmazonawsIotAwsiotserviceState, RegisteredThing, RegisteredThingType,
        ThingConfiguration, ThingTypeConfiguration,
    };

    /// The region every fixture record's ARN is minted for.
    const REGION: &str = "us-east-1";

    /// The wait the refusal's own sentence names — "Please wait for 5 minutes after
    /// deprecation and then retry" — read here as the OUTER bound a row may sit at: a caller
    /// that waits it out always succeeds, and a caller that retries sooner must not have to
    /// wait it out, which is the rule these rows are about.
    const SENTENCE_WAIT: Duration = Duration::from_secs(5 * 60);

    /// A registry holding one thing type deprecated `elapsed` before the instant the delete
    /// is made at, with one thing per name in `things` associated with it. Returns the
    /// registry and that instant.
    fn registry(
        thing_type_name: &str,
        elapsed: Duration,
        things: &[&str],
    ) -> (ComAmazonawsIotAwsiotserviceState, SystemTime) {
        // A base far from the epoch, so a row that dates a deprecation AHEAD of the delete
        // is representable too.
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let deprecated_at = now
            .checked_sub(elapsed)
            .expect("an instant that far back is representable");
        let mut state = ComAmazonawsIotAwsiotserviceState::default();
        let mut thing_type = RegisteredThingType::new(
            thing_type_name.to_string(),
            "a1b2c3".to_string(),
            crate::state::thing_type_arn(REGION, thing_type_name),
            ThingTypeConfiguration::default(),
            BTreeMap::new(),
            deprecated_at,
        );
        thing_type.deprecation_date = Some(deprecated_at);
        state
            .thing_types
            .insert(thing_type_name.to_string(), thing_type);
        for thing_name in things {
            state.things.insert(
                (*thing_name).to_string(),
                RegisteredThing::new(
                    (*thing_name).to_string(),
                    format!("{thing_name}-id"),
                    crate::state::thing_arn(REGION, thing_name),
                    ThingConfiguration {
                        thing_type_name: Some(thing_type_name.to_string()),
                        ..ThingConfiguration::default()
                    },
                ),
            );
        }
        (state, now)
    }

    /// The thing type names every table runs over: the forms and lengths `ThingTypeName`
    /// admits (`smithy_query` shape `ThingTypeName`: `length 1..128`, `pattern
    /// ^[a-zA-Z0-9:_-]+$`), so no row stands on one spelling.
    fn thing_type_names() -> Vec<(&'static str, String)> {
        vec![
            ("a single-character name", "t".to_string()),
            (
                "a name carrying every admitted character class",
                "Sensor:Type_9-x".to_string(),
            ),
            ("a name at the modelled maximum length", "n".repeat(128)),
        ]
    }

    /// RULE: the wait a delete is gated by after a deprecation is the transition this
    /// service's own clock owes — refused until that span has passed from the recorded
    /// instant and accepted from it onwards — so a caller that simply retries completes the
    /// documented deprecate-then-delete procedure instead of having to wait out the minutes
    /// the refusal's sentence names.
    #[test]
    fn a_deprecation_settles_at_the_services_own_span_not_at_the_sentences_minutes() {
        // The rows span where the delete falls relative to the deprecation: on the instant
        // itself, a hair short of the span, exactly on it, and then at instants a wait of
        // minutes would still be refusing — including one second short of the five minutes
        // the refusal's own sentence names, and past them.
        let rows: Vec<(&str, Duration, bool)> = vec![
            ("the instant of the deprecation", Duration::ZERO, false),
            (
                "a millisecond short of the service's own span",
                DEPRECATION_EFFECTIVE_SPAN - Duration::from_millis(1),
                false,
            ),
            (
                "exactly the service's own span",
                DEPRECATION_EFFECTIVE_SPAN,
                true,
            ),
            ("five seconds after the deprecation", Duration::from_secs(5), true),
            ("twenty seconds after the deprecation", Duration::from_secs(20), true),
            ("a minute after the deprecation", Duration::from_secs(60), true),
            (
                "a second short of the minutes the sentence names",
                SENTENCE_WAIT - Duration::from_secs(1),
                true,
            ),
            (
                "a second past the minutes the sentence names",
                SENTENCE_WAIT + Duration::from_secs(1),
                true,
            ),
        ];

        for (name_case, thing_type_name) in thing_type_names() {
            for (row, elapsed, accepted) in &rows {
                let case = format!("{name_case} / {row}");
                let (mut state, now) = registry(&thing_type_name, *elapsed, &[]);
                let outcome = state.delete_thing_type(&thing_type_name, now);
                if *accepted {
                    assert!(
                        matches!(outcome, Ok(ThingTypeDeletion::Removed)),
                        "case {case:?}: the delete must remove the type, got {outcome:?}"
                    );
                    assert!(
                        !state.thing_types.contains_key(&thing_type_name),
                        "case {case:?}: the removed type must leave the registry, got {:?}",
                        state.thing_types.keys().collect::<Vec<_>>()
                    );
                } else {
                    let Err(ThingTypeDeletionRefusal::WithinDeprecationWait(refused_name)) =
                        &outcome
                    else {
                        panic!(
                            "case {case:?}: a delete inside the span must be refused as a \
                             deprecation that has not settled, got {outcome:?}"
                        );
                    };
                    assert_eq!(
                        refused_name, &thing_type_name,
                        "case {case:?}: the refusal must name the type the request named, got \
                         {refused_name:?}"
                    );
                    // A refused delete writes nothing: the type survives, still deprecated.
                    let survivor = state
                        .thing_types
                        .get(&thing_type_name)
                        .unwrap_or_else(|| panic!("case {case:?}: the type must survive"));
                    assert!(
                        survivor.is_deprecated(),
                        "case {case:?}: the survivor must still be deprecated, got {survivor:?}"
                    );
                }
            }
        }
    }

    /// RULE: once the deprecation has settled the delete is decided by the STATE the
    /// account holds — a thing still naming the type is the step the refusal states, and the
    /// same delete goes through once nothing names it — so no refusal is left that only the
    /// clock could clear.
    #[test]
    fn a_settled_deprecation_leaves_only_the_associated_things_step() {
        // The rows differ in how many things name the type; the delete is made well past the
        // service's own span in every one, so the wait is never what is outstanding.
        for (case, things) in [
            ("one associated thing", vec!["sensor-a"]),
            (
                "three associated things",
                vec!["sensor-b", "sensor-c", "sensor-d"],
            ),
        ] {
            let thing_type_name = "fleet-sensor";
            let (mut state, now) = registry(thing_type_name, Duration::from_secs(60), &things);

            let refused = state.delete_thing_type(thing_type_name, now);
            let Err(ThingTypeDeletionRefusal::AssociatedThings(refused_name)) = &refused else {
                panic!(
                    "case {case:?}: a settled deprecation with things on the type must be \
                     refused for those things, got {refused:?}"
                );
            };
            assert_eq!(
                refused_name, thing_type_name,
                "case {case:?}: the refusal must name the type the request named, got \
                 {refused_name:?}"
            );
            assert!(
                state.thing_types.contains_key(thing_type_name),
                "case {case:?}: a refused delete must leave the type in the registry"
            );

            // Every thing stops naming the type, which is the only step left: the delete the
            // same instant then goes through, so the caller never waits on the clock again.
            for thing_name in &things {
                let thing = state
                    .things
                    .get_mut(*thing_name)
                    .unwrap_or_else(|| panic!("case {case:?}: the fixture holds {thing_name}"));
                thing.configuration.thing_type_name = None;
            }
            let deleted = state.delete_thing_type(thing_type_name, now);
            assert!(
                matches!(deleted, Ok(ThingTypeDeletion::Removed)),
                "case {case:?}: a delete with nothing naming the type must succeed, got \
                 {deleted:?}"
            );
            assert!(
                !state.thing_types.contains_key(thing_type_name),
                "case {case:?}: the removed type must leave the registry"
            );
        }
    }

    /// RULE: a deprecation instant the clock has not reached has not settled either, so the
    /// delete is refused rather than accepted on a negative elapsed span.
    #[test]
    fn a_deprecation_dated_ahead_of_the_delete_has_not_settled() {
        for (case, ahead) in [
            ("a second ahead of the delete", Duration::from_secs(1)),
            ("an hour ahead of the delete", Duration::from_secs(3_600)),
        ] {
            let thing_type_name = "sensor-type";
            let (mut state, now) = registry(thing_type_name, Duration::ZERO, &[]);
            let deprecated_at = now
                .checked_add(ahead)
                .expect("an instant that far ahead is representable");
            state
                .thing_types
                .get_mut(thing_type_name)
                .expect("the fixture holds the type")
                .deprecation_date = Some(deprecated_at);

            let outcome = state.delete_thing_type(thing_type_name, now);
            assert!(
                matches!(
                    outcome,
                    Err(ThingTypeDeletionRefusal::WithinDeprecationWait(_))
                ),
                "case {case:?}: a deprecation the clock has not reached must refuse the \
                 delete, got {outcome:?}"
            );
            assert!(
                state.thing_types.contains_key(thing_type_name),
                "case {case:?}: a refused delete must leave the type in the registry"
            );
        }
    }
}
