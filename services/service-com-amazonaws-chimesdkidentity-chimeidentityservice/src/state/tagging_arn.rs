// SPDX-License-Identifier: CC0-1.0

//! The ONE rule that decides whether a tagging call may address a `ResourceARN`.
//!
//! `TagResource`, `UntagResource` and `ListTagsForResource` serve the family's three generic
//! tagging routes, and the question they each have to answer first is the same one: may a
//! tagging call address this ARN, and if not, which error class and which sentence does the
//! refusal carry. What those handlers cannot share is the error ENUM — each operation's
//! generated enum is its own type — so the decision is stated here once and each handler
//! only wraps it in the variant of its own enum. A change to the rule is then made in one
//! place and the three answers cannot drift apart.
//!
//! Two stores answer it, LOCKED TOGETHER in the lock order [`super::chime_tags`] documents
//! — this service's own store first, the family's shared tag directory second
//! ([`lock_store_and_tag_directory`]) — and both held by the caller from the verdict through
//! the directory read or write that verdict admits. The verdict and that access are one
//! call's view of ONE resource: a delete landing between them would have a handler write
//! tags under an ARN whose resource is already gone, which no later delete withdraws, or
//! report the tags of a resource that no longer exists.
//!
//! * This service's store knows whether an ARN of its own still names a live resource, and
//!   whether the `AppInstance` behind it has been deleted
//!   ([`super::UnresolvedArn`]).
//! * The shared directory carries the class and the wording the member that OWNS a
//!   withdrawn resource serves for a tagging call naming it, because this service serves the
//!   tagging routes for every member's resource and cannot read a sibling's store.
//!
//! What a tag WRITE APPLIES is stated here once for the same reason ([`persisted_tag_pairs`]):
//! the tagging call and every create that carries `Tags` hand the pairs to the one shared
//! directory, whose write is a merge over the order it is given, so a route that re-ordered
//! the list first would resolve a key the request repeats to a different value than the others
//! do. The create-time half of that rule is stated here too — the pairs a create's `Tags`
//! member persists ([`create_time_tag_pairs`]) and the request fingerprint taken over them
//! ([`tagged_request_fingerprint`]) — because all three creates that carry the member resolve
//! them identically: a copy that folded the pairs into its fingerprint in another order would
//! refuse a retry the other two replay.
//!
//! The WRITE itself is made in one place as well ([`write_tags`]), so the one refusal it can
//! earn is reported where the outcome is read rather than at each route that asks for the
//! write. A CREATE's write is made through one more statement on top of it
//! ([`write_create_time_tags`]), which holds the shared directory for the write alone and
//! releases it before the rollback a refused create owes: that rollback reaches other stores,
//! and every shared directory of this family states that no caller holds one of them while
//! taking another store.
//!
//! The wording of the other refusal a tag WRITE earns — the pairs would take the resource
//! past the tag count the family's `TagList` bounds it by, so the shared directory stores
//! none of them ([`too_many_tags_message`]) — is stated here for the same reason: `TagResource`
//! and every create that carries `Tags` answer that one refusal, so they cannot word it
//! differently either.
//!
//! The same rule read the other way round is what this service's own deletes PUBLISH:
//! [`withdrawal_for`] answers, for an ARN this service has just stopped holding, the class,
//! the `Code` and the wording a tagging call naming it earns here, and a delete records that
//! refusal in the shared directory. Both directions read the one refusal
//! ([`unresolved_tagging_refusal`]), which in turn reads the class and the `Code` from the
//! crate's single statement of that decision
//! ([`super::unresolved_arn::classify_unresolved_arn`], which every operation addressed by
//! an ARN of this service reads too) and supplies only the sentence a tagging call words an
//! absent resource with. So neither direction states a class, a code or a sentence of its
//! own: the refusal a sibling serves for one of this service's deleted ARNs is the refusal
//! this service serves for it, and the refusal a tagging call earns for an unresolvable ARN
//! is the one a describe, an update or a delete earns for it — `Code` included, which is the
//! member a client branches on.

use ::std::sync::MutexGuard;

use ::service_common::chime_tags::{ChimeTagDirectory, Tagged, Withdrawal, WithdrawnClass};

use super::unresolved_arn::{classify_unresolved_arn, UnresolvedClass, UnresolvedDecision};
use super::{ComAmazonawsChimesdkidentityChimeidentityserviceState, UnresolvedArn};
use crate::ops::types::Tag;

/// The `Code` the modelled `ResourceLimitExceededException` (HTTP 400) carries.
pub const RESOURCE_LIMIT_EXCEEDED_CODE: &str = "ResourceLimitExceeded";

/// The sentence a refusal of a tag WRITE carries when the pairs it asks for would take the
/// resource past the tag count the family's `TagList` bounds it by.
///
/// One function because the shared directory refuses such a write the same way wherever it
/// is made — it stores nothing — and every route of this service that writes tags has to
/// report that refusal: the tagging call itself and each create that carries `Tags`. The
/// count is the one the refused merge would have reached, which is what tells a caller how
/// far past the maximum its request was.
pub fn too_many_tags_message(requested: usize, resource_arn: &str) -> String {
    format!(
        "{requested} tags were requested for {resource_arn}, which is more than the maximum \
         of {} tags per resource",
        ::service_common::chime_tags::MAX_TAGS_PER_RESOURCE
    )
}

/// The pairs a requested `Tags` list actually PERSISTS, in the form every route of this
/// service that writes tags hands the shared directory: one entry per tag key, carrying the
/// value the list names LAST for that key, in key order.
///
/// `TagList` is a plain list with no `@uniqueItems`
/// (`smithy_query(query="shape",shape="TagList")`), so one request may legally carry the same
/// key twice with different values, and the directory's write is a MERGE over the order it is
/// handed ([`ChimeTagDirectory::tag`]): the value a repeated key ends up with is the one that
/// arrives LAST. So the pairs a tag write applies are the pairs the request carries, in
/// request order — collapsed here, which is the same rule stated once: the value kept for a
/// key is the last one the caller sent, whichever route serves the write. One function
/// because this service writes tags from four places — the tagging call and each create that
/// carries `Tags` — and a route that re-ordered the list before the merge would store, for a
/// repeated key, a value the request never named last.
///
/// Collapsing the repeats rather than passing the list straight through is also what lets a
/// create's idempotency FINGERPRINT be taken over the result: it is in key order, so the same
/// pairs sent in another order are the same request, while a list that repeats a key keeps the
/// value it actually persists and so is not read as a request that persists another.
pub fn persisted_tag_pairs<I>(pairs: I) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut persisted: ::std::collections::BTreeMap<String, String> =
        ::std::collections::BTreeMap::new();
    for (key, value) in pairs {
        persisted.insert(key, value);
    }
    persisted.into_iter().collect()
}

/// The pairs a CREATE's `Tags` member persists, for the three creates of this service that
/// carry one (`smithy_query(query="digest")`: `CreateAppInstance`, `CreateAppInstanceUser`
/// and `CreateAppInstanceBot`).
///
/// `Tags` is `TagList, len 1..50`, so the member is either absent or non-empty, and the list
/// it carries is resolved by the one rule every tag write of this service applies
/// ([`persisted_tag_pairs`]): a repeated key keeps the value the request names LAST for it,
/// and the result is in key order. One function because a create that resolved its own list
/// could persist, for a repeated key, a value another route would not — and because the
/// result is also what the create's idempotency FINGERPRINT is taken over
/// ([`tagged_request_fingerprint`]), so a create that re-ordered it would read one request as
/// two.
pub fn create_time_tag_pairs(tags: Option<Vec<Tag>>) -> Vec<(String, String)> {
    persisted_tag_pairs(
        tags.unwrap_or_default()
            .into_iter()
            .map(|tag| (tag.key, tag.value)),
    )
}

/// The fingerprint of a create request that carries `Tags`: the members the create persists,
/// in the one fixed order the caller of this function states them in, followed by the pairs
/// it applies.
///
/// `pairs` is the list as [`create_time_tag_pairs`] resolved it — in KEY order — which is
/// what makes a tag set unordered to the fingerprint: the same pairs sent in another order
/// are the same request and REPLAY, while a list that persists other tags is a different
/// request. Each pair goes in as two fields, which [`super::request_fingerprint`] length-
/// prefixes, so no key and value can run together into the same bytes as another pair's.
///
/// One function because all three creates that carry `Tags` fold the same pairs into their
/// own field list: a copy that folded them differently — or not in key order — would answer
/// the modelled conflict for a retry the other two replay.
pub fn tagged_request_fingerprint(fields: &[Option<&str>], pairs: &[(String, String)]) -> String {
    let mut fields: Vec<Option<&str>> = fields.to_vec();
    for (key, value) in pairs {
        fields.push(Some(key.as_str()));
        fields.push(Some(value.as_str()));
    }
    super::request_fingerprint(&fields)
}

/// The modelled `ResourceLimitExceededException` (HTTP 400) a tag WRITE earns, as the two
/// members it carries.
///
/// The `Code` and the `Message` rather than an error value: each operation's generated error
/// enum is its own type, so the handler that made the write wraps these in the
/// resource-limit variant of its OWN enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooManyTagsRefusal {
    /// The refusal's `Code` member, which is what a client branches on.
    pub code: String,
    /// The refusal's `Message` member.
    pub message: String,
}

/// Apply `pairs` to `resource_arn` in the family's shared tag directory, or the ONE refusal
/// that write can earn.
///
/// The directory's write is a merge that stores NOTHING when the merged set would take the
/// resource past the tag count the family's `TagList` bounds it by, and that is the
/// resource-limit error every route of this service that writes tags declares — so the
/// outcome is read and reported here rather than at each of those routes: the tagging call
/// itself and each create that carries `Tags`. A refused write leaves the directory exactly
/// as it was, so a create that earns this refusal has only its own just-stored resource to
/// take back out, which is the caller's one line.
///
/// No pairs is no write: a create whose `Tags` member is absent carries none, and the
/// directory holds a bounded number of RESOURCES, so an entry with no tags would take a place
/// a tagged resource needs and evict the oldest one that has some.
pub fn write_tags(
    directory: &mut ChimeTagDirectory,
    resource_arn: &str,
    pairs: Vec<(String, String)>,
) -> Result<(), TooManyTagsRefusal> {
    if pairs.is_empty() {
        return Ok(());
    }
    match directory.tag(resource_arn, pairs) {
        Tagged::Stored => Ok(()),
        Tagged::TooManyTags(requested) => Err(TooManyTagsRefusal {
            code: RESOURCE_LIMIT_EXCEEDED_CODE.to_string(),
            message: too_many_tags_message(requested, resource_arn),
        }),
    }
}

/// Whether the ARN a create has just minted is one an earlier delete can have WITHDRAWN in
/// the family's shared tag directory.
///
/// Read by [`write_create_time_tags`], which releases such a withdrawal once the create's tag
/// write stands: the resource that ARN names exists again, so the record of the earlier
/// deletion must not outlive it and have a sibling refuse a tagging call for a live resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MintedArn {
    /// The create minted the ARN from identifiers the CALLER chose, so the same ARN can have
    /// been handed out — and deleted — before.
    FromCallerIdentifiers,
    /// The create minted the ARN around a freshly generated id, which no earlier delete can
    /// have named, so the directory holds no withdrawal to release.
    FreshlyGenerated,
}

/// A create's tag WRITE and the ROLLBACK a refused one owes, made in the order the family's
/// shared directories document: the directory's guard is taken for the WRITE ALONE and
/// RELEASED before `roll_back` runs.
///
/// Every shared directory of this family states that a writer takes this service's own store
/// first and the directory second, and that no caller holds one of them while taking another
/// store — which is what makes the order between any two of them un-invertible. A refused
/// create has to reach other stores to undo itself: its own record out of this service's
/// store, and, for a create that also PUBLISHED its resource in another shared directory,
/// that directory too. So the rollback must run with this directory released, and the write
/// is made here, under a guard that cannot outlive the call, rather than under one a handler
/// holds across its rollback — a handler that held it would establish an order between two
/// shared directories that nothing at its call site states, and a later writer taking those
/// two the other way round would deadlock.
///
/// One function because all three creates of this service that carry `Tags` make the same
/// write and owe the same discipline (`smithy_query(query="digest")`: `CreateAppInstance`,
/// `CreateAppInstanceUser` and `CreateAppInstanceBot`), and a copy that nested its rollback
/// under the guard would be invisible at the call site that has to be audited for it.
///
/// `minted` says whether a withdrawal can stand against the ARN this create minted; it is
/// released under the same guard as the write it belongs to, so no reader sees the tags of a
/// resource whose ARN still reads as withdrawn. A refused write releases nothing: the create
/// does not stand.
pub fn write_create_time_tags<R: FnOnce()>(
    directory: &::engine::ServiceState<ChimeTagDirectory>,
    resource_arn: &str,
    pairs: Vec<(String, String)>,
    minted: MintedArn,
    roll_back: R,
) -> Result<(), TooManyTagsRefusal> {
    // The guard lives in this block and nowhere else: whatever the caller's `roll_back` has
    // to lock, it cannot be nested under this directory.
    let refusal = {
        let mut directory = directory.lock();
        match write_tags(&mut directory, resource_arn, pairs) {
            Ok(()) => {
                if minted == MintedArn::FromCallerIdentifiers {
                    let _readmitted = directory.readmit(resource_arn);
                }
                return Ok(());
            }
            Err(refusal) => refusal,
        }
    };
    roll_back();
    Err(refusal)
}

/// Which of the two client-error shapes every tagging operation of this model declares the
/// refusal belongs to, with the `Code` and `Message` it carries.
///
/// The CLASS rather than an error value: the handler that serves the call wraps this in the
/// matching variant of its own generated error enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaggingArnRefusal {
    /// The modelled `BadRequestException` (HTTP 400).
    BadRequest {
        /// The refusal's `Code` member, which is what a client branches on.
        code: String,
        /// The refusal's `Message` member.
        message: String,
    },
    /// The modelled `ForbiddenException` (HTTP 403).
    Forbidden {
        /// The refusal's `Code` member.
        code: String,
        /// The refusal's `Message` member.
        message: String,
    },
}

/// The sentence a refusal of an ARN this service holds no resource for carries.
///
/// One function because it is answered twice: to the caller of a tagging call this service
/// serves ([`tagging_arn_refusal`]), and to the shared directory when a delete withdraws the
/// ARN ([`withdrawal_for`]). It names no resource KIND because this service serves the
/// family's tagging routes for every member's resource, so the kind behind an ARN a tagging
/// call names is not this service's to state.
fn absent_resource_message(resource_arn: &str) -> String {
    format!("resource {resource_arn} does not exist")
}

impl From<UnresolvedDecision> for TaggingArnRefusal {
    /// The one unresolved-ARN decision, reported in the enum the three tagging routes answer
    /// with: those routes declare no 404 shape, so an absence is the modelled
    /// `BadRequestException`. Only the class picks the variant; the `Code` and the sentence
    /// are the decision's, carried through unchanged.
    fn from(decision: UnresolvedDecision) -> Self {
        let UnresolvedDecision {
            class,
            code,
            message,
        } = decision;
        let code = code.to_string();
        match class {
            UnresolvedClass::Absence => Self::BadRequest { code, message },
            UnresolvedClass::Forbidden => Self::Forbidden { code, message },
        }
    }
}

/// The refusal THIS service serves for a tagging call naming an ARN its own store holds no
/// resource under, for each reason it can hold none.
///
/// Reads the class and the `Code` from the ONE statement of that rule
/// ([`super::unresolved_arn::classify_unresolved_arn`]), which every operation addressed by
/// an ARN of this service reads too, and supplies only the sentence a tagging call words an
/// absent resource with; it states no class and no code of its own. Read in both directions:
/// forwards by the own-store half of [`tagging_arn_refusal`], and backwards by
/// [`withdrawal_for`], which publishes this very refusal for an ARN a delete has just
/// released, so the refusal served off the published record and the refusal served out of
/// this store are one value, down to the `Code` a client branches on.
fn unresolved_tagging_refusal(
    unresolved: UnresolvedArn,
    resource_arn: &str,
) -> TaggingArnRefusal {
    classify_unresolved_arn(unresolved, || absent_resource_message(resource_arn)).into()
}

/// What a delete of `resource_arn` records in the family's shared directory: the class, the
/// `Code` and the wording THIS service answers a tagging call naming that ARN with, now that
/// it holds no resource under it.
///
/// A delete withdraws an ARN rather than only dropping its tags because the member that
/// serves the next tagging call naming it may be a sibling, which cannot read this store:
/// without the record it would take the ARN at its word and report a deleted resource as a
/// live, untagged one. The refusal published is the one [`unresolved_tagging_refusal`]
/// states, the same value the own-store half of [`tagging_arn_refusal`] answers with, so
/// what a sibling serves and what this service serves for one of its own deleted ARNs cannot
/// drift apart — the record carries the `Code` instead of leaving the serving member to
/// re-derive one from the class, which is what let the two disagree.
///
/// Call it with the store AFTER the removal, so the ARN already reads as one this service
/// does not hold.
pub fn withdrawal_for(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    resource_arn: &str,
) -> Withdrawal {
    match unresolved_tagging_refusal(store.unresolved_arn(resource_arn), resource_arn) {
        TaggingArnRefusal::BadRequest { code, message } => {
            Withdrawal::new(WithdrawnClass::InvalidRequest, code, message)
        }
        TaggingArnRefusal::Forbidden { code, message } => {
            Withdrawal::new(WithdrawnClass::Forbidden, code, message)
        }
    }
}

/// This service's own store and the family's shared tag directory, LOCKED TOGETHER in the
/// order [`super::chime_tags`] documents — this service's store first, the shared directory
/// second.
///
/// A tagging call spans the two stores to serve ONE fact about one resource: that it exists
/// and carries these tags, or that it is gone and its ARN addresses nothing. So the verdict
/// ([`tagging_arn_refusal`]) and the directory read or write it admits are made under BOTH
/// guards, held across the pair: a delete of this service's own resource publishes its two
/// halves — the record removed from this store, the ARN withdrawn in the shared directory —
/// under the same two guards, so a handler that released the store between its verdict and
/// its write would let that delete land in between and store tags under an ARN no resource
/// is held under, which no later delete withdraws and no tagging route can read or remove.
///
/// Stating the order in ONE place is what keeps every call that spans the two taking the
/// guards the same way round, so the order cannot invert and no pair of them can deadlock.
pub fn lock_store_and_tag_directory<'stores>(
    state: &'stores ::engine::ServiceState<ComAmazonawsChimesdkidentityChimeidentityserviceState>,
    directory: &'stores ::engine::ServiceState<ChimeTagDirectory>,
) -> (
    MutexGuard<'stores, ComAmazonawsChimesdkidentityChimeidentityserviceState>,
    MutexGuard<'stores, ChimeTagDirectory>,
) {
    let store = state.lock();
    let tags = directory.lock();
    (store, tags)
}

/// Why a tagging call may not address `resource_arn`, or `None` when it may.
///
/// `store` is this service's own state and `directory` the family's shared ARN-keyed tag
/// directory, BOTH already locked by the caller ([`lock_store_and_tag_directory`]) and held
/// across the directory read or write this verdict admits, so no delete can land between the
/// two.
///
/// Reads only: whichever way it answers, neither store is changed.
#[must_use]
pub fn tagging_arn_refusal(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    directory: &ChimeTagDirectory,
    resource_arn: &str,
) -> Option<TaggingArnRefusal> {
    // `None` when the ARN names a resource a tagging call may address; otherwise WHY
    // it does not, which is what decides the refusal.
    let unresolved = (!store.taggable(resource_arn)).then(|| store.unresolved_arn(resource_arn));
    if let Some(unresolved) = unresolved {
        return Some(unresolved_tagging_refusal(unresolved, resource_arn));
    }

    // An ARN whose OWNING member has deleted the resource it named is refused with that
    // member's own refusal: this service serves the family's shared tagging routes for every
    // member's resource and cannot read a sibling's store, so the fact that the resource is
    // gone is read from the shared directory its owner recorded it in. Only the CLASS is
    // mapped, onto the shape THIS model declares for it; the `Code` and the sentence are the
    // owner's, carried through unchanged, because a code re-derived from the class here
    // would differ from the one the owner itself serves for that ARN.
    directory.withdrawn_refusal(resource_arn).cloned().map(
        |Withdrawal {
             class,
             code,
             message,
         }| match class {
            WithdrawnClass::InvalidRequest => TaggingArnRefusal::BadRequest { code, message },
            WithdrawnClass::Forbidden => TaggingArnRefusal::Forbidden { code, message },
        },
    )
}

#[cfg(test)]
mod tests {
    //! The create-time tag WRITE of this service, and the lock discipline its ROLLBACK owes.
    //!
    //! The RULE pinned here: a create holds the family's shared tag directory for the WRITE
    //! ALONE. The write is a merge the directory refuses — storing nothing — when it would
    //! take the resource past the tag count the family's `TagList` bounds it by, and the
    //! create that earns that refusal has to undo itself across OTHER stores, so the
    //! directory's guard is released before that rollback runs. Every shared directory of
    //! this family states that no caller holds one of them while taking another store, which
    //! is what makes the order between any two of them un-invertible; a create whose rollback
    //! ran under the tag guard would establish an order between two of them that nothing at
    //! its call site states.
    //!
    //! The rows span what the rule generalises over: how many pairs the write carries (none,
    //! one, the per-resource maximum, one key past it, far past it), whether the pairs merge
    //! onto tags the ARN already carries, and which kind of ARN the create minted — one built
    //! from identifiers the caller chose, which an earlier delete can have withdrawn, and one
    //! carrying a freshly generated id, which it cannot.

    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    /// An ARN of this service's own app-instance space, which the rule does not read: the
    /// write and its rollback discipline are the same for every ARN a create mints.
    const ARN: &str = "arn:aws:chime:us-east-1:000000000000:app-instance/11111111-1111-1111-1111-111111111111";

    /// How long a row waits for another party to take the shared tag directory.
    ///
    /// Generous, and a bound on WAITING rather than a measurement: a directory nothing holds
    /// is taken at once, so only a guard still held reaches this deadline, and nothing here
    /// asserts on how long anything took.
    const TAKEN_DEADLINE: Duration = Duration::from_secs(30);

    /// Whether another party can take the shared tag directory while this call runs.
    ///
    /// A thread of its own and a channel, because a guard still held blocks the asking thread
    /// for good: that the directory cannot be taken is the answer the row reads, not a reason
    /// to leave the test hanging.
    fn another_party_can_take(directory: &::engine::ServiceState<ChimeTagDirectory>) -> bool {
        let handle = directory.clone();
        let (took, reports) = mpsc::channel();
        thread::spawn(move || {
            drop(handle.lock());
            let _ = took.send(());
        });
        reports.recv_timeout(TAKEN_DEADLINE).is_ok()
    }

    /// `count` pairs under `prefix`, so a row's own keys cannot collide with the keys another
    /// part of the same row wrote.
    fn pairs(prefix: &str, count: usize) -> Vec<(String, String)> {
        (0..count)
            .map(|index| (format!("{prefix}{index:03}"), "v".to_string()))
            .collect()
    }

    /// One row: the tags the ARN already carries, the pairs the create's `Tags` asks for, the
    /// kind of ARN the create minted, and the count a refused merge would have reached.
    struct WriteCase {
        case: &'static str,
        held: usize,
        requested: usize,
        minted: MintedArn,
        /// `Some(count)` when the merge is past the per-resource maximum, which is the one
        /// refusal this write can earn; `None` when the directory takes it.
        refused: Option<usize>,
    }

    /// RULE: a create's tag write holds the shared tag directory for the write alone — the
    /// guard is released before the rollback a refused write owes runs — and a refused write
    /// stores nothing, releases no withdrawal and reports the family's one resource-limit
    /// refusal.
    #[test]
    fn a_create_time_tag_write_releases_the_shared_directory_before_its_rollback() {
        // The per-resource maximum the family's `TagList` bounds a resource by
        // (`::service_common::chime_tags::MAX_TAGS_PER_RESOURCE`).
        let max = ::service_common::chime_tags::MAX_TAGS_PER_RESOURCE;

        let rows = [
            WriteCase {
                case: "a create carrying no Tags at all",
                held: 0,
                requested: 0,
                minted: MintedArn::FreshlyGenerated,
                refused: None,
            },
            WriteCase {
                case: "one pair, on an ARN carrying none",
                held: 0,
                requested: 1,
                minted: MintedArn::FreshlyGenerated,
                refused: None,
            },
            WriteCase {
                case: "the whole TagList, which is the per-resource maximum",
                held: 0,
                requested: max,
                minted: MintedArn::FreshlyGenerated,
                refused: None,
            },
            WriteCase {
                case: "one key past the maximum",
                held: 0,
                requested: max + 1,
                minted: MintedArn::FreshlyGenerated,
                refused: Some(max + 1),
            },
            WriteCase {
                case: "twice the maximum",
                held: 0,
                requested: max * 2,
                minted: MintedArn::FreshlyGenerated,
                refused: Some(max * 2),
            },
            WriteCase {
                case: "a merge one key past the maximum over tags the ARN already carries",
                held: max,
                requested: 1,
                minted: MintedArn::FromCallerIdentifiers,
                refused: Some(max + 1),
            },
            WriteCase {
                case: "one pair on an ARN built from identifiers the caller chose",
                held: 0,
                requested: 1,
                minted: MintedArn::FromCallerIdentifiers,
                refused: None,
            },
            WriteCase {
                case: "a merge that stays at the maximum, on a caller-named ARN",
                held: max - 1,
                requested: 1,
                minted: MintedArn::FromCallerIdentifiers,
                refused: None,
            },
        ];

        for row in rows {
            let WriteCase {
                case,
                held,
                requested,
                minted,
                refused,
            } = row;
            let engine = ::engine::InMemoryEngine::new();
            let directory = engine.state::<ChimeTagDirectory>();

            // A withdrawal standing against the ARN, so whether the write RELEASES it is
            // observable: it is recorded first because recording one drops the tags held for
            // the ARN.
            directory.lock().withdraw(
                ARN,
                Withdrawal::new(WithdrawnClass::InvalidRequest, "NotFound", "gone"),
            );
            let already_held = pairs("held", held);
            if !already_held.is_empty() {
                assert_eq!(
                    directory.lock().tag(ARN, already_held.clone()),
                    Tagged::Stored,
                    "case {case:?}: expected the {held} tags the row starts from to be stored"
                );
            }

            let mut rollbacks = 0_usize;
            let mut free_during_rollback = None;
            let outcome = write_create_time_tags(
                &directory,
                ARN,
                pairs("new", requested),
                minted,
                || {
                    rollbacks += 1;
                    // The rollback of a real create takes a SECOND shared directory, so what
                    // the rule requires here is that this directory is no longer held.
                    free_during_rollback = Some(another_party_can_take(&directory));
                },
            );

            let left = directory.lock().tags_of(ARN);
            let withdrawn = directory.lock().withdrawn_refusal(ARN).is_some();
            match refused {
                Some(count) => {
                    let expected = TooManyTagsRefusal {
                        code: RESOURCE_LIMIT_EXCEEDED_CODE.to_string(),
                        message: too_many_tags_message(count, ARN),
                    };
                    assert_eq!(
                        outcome.as_ref().err(),
                        Some(&expected),
                        "case {case:?}: expected the family's one resource-limit refusal, got \
                         {outcome:?}"
                    );
                    assert_eq!(
                        rollbacks, 1,
                        "case {case:?}: expected a refused write to run the caller's rollback \
                         exactly once, got {rollbacks}"
                    );
                    assert_eq!(
                        free_during_rollback,
                        Some(true),
                        "case {case:?}: expected the shared tag directory to be free while the \
                         rollback ran, so the rollback's own second shared directory cannot \
                         nest under it"
                    );
                    assert_eq!(
                        left, already_held,
                        "case {case:?}: expected a refused write to leave the tags as they \
                         were, got {left:?}"
                    );
                    assert!(
                        withdrawn,
                        "case {case:?}: expected a refused write to leave the withdrawal \
                         standing, because the create does not stand"
                    );
                }
                None => {
                    assert!(
                        outcome.is_ok(),
                        "case {case:?}: expected the directory to take the write, got {outcome:?}"
                    );
                    assert_eq!(
                        rollbacks, 0,
                        "case {case:?}: expected no rollback for a write the directory took, \
                         got {rollbacks}"
                    );
                    let mut expected = already_held.clone();
                    expected.extend(pairs("new", requested));
                    expected.sort();
                    assert_eq!(
                        left, expected,
                        "case {case:?}: expected the merged pairs, got {left:?}"
                    );
                    assert_eq!(
                        withdrawn,
                        minted == MintedArn::FreshlyGenerated,
                        "case {case:?}: expected a withdrawal against a caller-named ARN to be \
                         released by a write that stands, and one against a freshly generated \
                         ARN to be left alone"
                    );
                }
            }
        }
    }
}
