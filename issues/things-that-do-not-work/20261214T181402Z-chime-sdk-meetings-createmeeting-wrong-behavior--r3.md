Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: e705ecdf7dd457da7db93e69628c53dc2b594e23

# CreateMeeting never publishes the meeting ARN as a live resource, so a sibling Chime member serving /tags reports a never-created meeting as a live, untagged resource

_Filed: 2026-12-14T18:14:02Z_
_Operation: CreateMeeting | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e705ecdf7dd457da7db93e69628c53dc2b594e23`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate implements only HALF of the owner-side protocol of the family's shared, ARN-keyed tag directory.

`DeleteMeeting` publishes the DELETION fact into that directory (`tags.withdraw(arn, ended_meeting_withdrawal())`) with an explicit comment saying it does so precisely because "the member that serves the next tagging call may be a sibling that cannot read this store". But the create path (`crate::state::create_meeting`, shared by `CreateMeeting` and `CreateMeetingWithAttendees`) writes NOTHING about the meeting's EXISTENCE into the same directory — it writes only the create-time tag pairs. Nothing in this crate ever calls `ChimeTagDirectory::publish_live_resource`, the counterpart the directory documents as "what the member OWNING a resource type calls from its create", and nothing ever calls `release_live_resource` on delete either.

Consequence: a `/tags` request that names no endpoint is served by the family's DECLARED tagging owner — `identity-chime` (`services/common/src/chime_family.rs:162`), not this service. That sibling cannot read this store, so for a `…:chime:<region>:<acct>:meeting/<guid>` ARN it passes `own_resource_exists = None` into `addresses_taggable_resource`, which is `own_resource_exists.unwrap_or(true)` — the ARN is taken at its word. Because the `meeting` resource TYPE is never published, `withdrawn_refusal` has no published live-set to consult either, so the sibling serves the call: `ListTagsForResource` answers 200 with an empty `Tags` list, and `TagResource` STORES tags, for a `MeetingId` no meeting was ever created under. The exact same request addressed at this service's own endpoint is refused with the modelled `BadRequestException` / "Invalid meeting id". One ARN therefore earns two opposite verdicts depending on which family member the request reached — the inconsistency the shared directory's published-type record exists to rule out, and the one this crate's own `state/tagging.rs` header claims to settle ("the same ARN has to earn the same verdict whichever of them a client happened to call").

Only the never-created case diverges: a meeting that EXISTED and was deleted is covered, because `DeleteMeeting` records a withdrawal. The missing create-side publication is what leaves the never-created case unprotected. Adding it changes none of THIS service's own answers, because `ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::tagging_refusal` short-circuits own-type ARNs from its own store before the directory is consulted.

## Evidence

The rule, in the shared directory this crate already reads and writes — services/common/src/chime_tags.rs:393-403:
```
/// Publish `resource_arn` as a LIVE resource of its type, with the refusal a tagging call
/// naming an ARN of that type which is not live earns.
///
/// What the member OWNING a resource type calls from its create, the counterpart of
/// [`Self::release_live_resource`] on its delete. The family's three generic tagging
/// routes are served by whichever member a request reached, and that member cannot read a
/// sibling's store, so without this it takes every ARN of a sibling's type at its word and
/// reports a resource nothing holds as a live, untagged one.
```
and services/common/src/chime_tags.rs:374-377:
```
/// * the ARN's resource TYPE is PUBLISHED and the ARN is not among its live ones
///   ([`Self::publish_live_resource`]) — which is the only way a member serving the call
///   can tell an ARN of a type it does not own and never held from one of a type whose
///   owner holds nothing under it.
```

This crate performs the DELETE half — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/delete_meeting.rs:177-183:
```
// A deleted meeting leaves no tags behind, and its ARN stops addressing a resource
// at all: both facts are recorded in the family's shared ARN-keyed directory,
// because the member that serves the next tagging call may be a sibling that
// cannot read this store.
```
and delete_meeting.rs:228-233:
```
if let Some(arn) = removed
    .as_ref()
    .and_then(|stored| stored.meeting.meeting_arn.as_deref())
{
    tags.withdraw(arn, crate::state::ended_meeting_withdrawal());
}
```

But the CREATE half is absent — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_creation.rs:138-149 is everything `create_meeting` writes to that directory:
```
// The pairs go to the family's shared directory, which is the one place any tagging
// call reads them from. `Tag$Value` may be empty but a tag always has both members, so
// the pairs are stored exactly as supplied.
let pairs: Vec<(String, String)> = request
    .tags
    .unwrap_or_default()
    .into_iter()
    .map(|tag| (tag.key, tag.value))
    .collect();
if !pairs.is_empty() {
    tags.tag(&arn, pairs);
}
```
A repo-wide grep for `publish_live_resource|release_live_resource` matches only `services/common/src/chime_tags.rs` and the voice-connector service; this crate matches neither symbol.

The sibling that serves the call — services/common/src/chime_family.rs:162:
```
pub const CHIME_FAMILY_TAGGING_ENDPOINT: &str = "identity-chime";
```
and this service does NOT claim an endpoint-less `/tags` request: service.rs:142-151 passes `|parts| addresses_meeting_space(path) && !addresses_meeting_dial_outs(path)` as its shared-space claim, which `/tags` does not satisfy.

What the sibling then decides — services/common/src/chime_tags.rs:509-512:
```
pub fn addresses_taggable_resource(resource_arn: &str, own_resource_exists: Option<bool>) -> bool {
    crate::arn::is_resource_arn_of(resource_arn, CHIME_ARN_NAMESPACE)
        && own_resource_exists.unwrap_or(true)
}
```
against what THIS service answers for the same ARN — src/state/tagging.rs:105-113:
```
if let Some(refusal) = store.tagging_refusal(resource_arn) {
    return Some(match refusal {
        TaggingRefusal::InvalidMeetingId => {
            TaggingAddressRefusal::BadRequest(invalid_meeting_id())
        }
```
with `INVALID_MEETING_ID_MESSAGE: &str = "Invalid meeting id"` (src/state.rs:346).

Test coverage: `tests/all/resource_tagging.rs:1020` ("RULE: a deleted meeting's two facts — that this service's store no longer holds it, and …") pins the DELETE-side publication; no test exercises a `meeting/<guid>` ARN that was never created against the family's declared tagging owner, which is the uncovered case.

## Steps to Reproduce

1. Start the emulator with both `service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice` and the family's declared tagging owner (`identity-chime`) mounted.
2. `POST /meetings` at the `meetings-chime` endpoint and note the shape of the returned `Meeting.MeetingArn`: `arn:aws:chime:<region>:<account>:meeting/<guid>`.
3. Build an ARN of that exact shape whose `<guid>` is a well-formed `GuidString` no meeting was ever created under, e.g. `arn:aws:chime:us-east-1:000000000000:meeting/00000000-0000-4000-8000-000000000000`.
4. Send `GET /tags?arn=<that ARN>` signed for `chime` but WITHOUT addressing the `meetings-chime` endpoint in `Host`/`:authority`, so `claims_chime_family_request` routes it to `CHIME_FAMILY_TAGGING_ENDPOINT` (`identity-chime`).
5. Observe HTTP 200 with an empty `Tags` list: the sibling passed `own_resource_exists = None`, `addresses_taggable_resource` returned true via `unwrap_or(true)`, and `withdrawn_refusal` found no published live-set for the `meeting` type because `create_meeting` never published one.
6. Send the same `GET /tags?arn=<that ARN>` at the `meetings-chime` endpoint and observe `BadRequestException` with `Code: BadRequest` and message `Invalid meeting id` — one ARN, two opposite verdicts.
7. Repeat step 4 with `POST /tags?operation=tag-resource` for the same non-existent ARN: the sibling accepts the call and stores tags under the ARN of a meeting that never existed.
