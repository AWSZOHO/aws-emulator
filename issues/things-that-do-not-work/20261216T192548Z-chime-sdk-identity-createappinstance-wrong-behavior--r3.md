Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# Creates never publish the app-instance ARN space as live in the shared tag directory, so a sibling Chime member serving /tags treats a never-created AppInstance/User/Bot ARN as a live, untaggable-nowhere resource

_Filed: 2026-12-16T19:25:48Z_
_Operation: CreateAppInstance | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate implements only the DELETE half of the owner-side protocol of the family's shared, ARN-keyed tag directory (`ChimeTagDirectory`).

Every delete in this crate records that one of its ARNs stopped naming a resource — `DeleteAppInstance`, `DeleteAppInstanceUser`, `DeleteAppInstanceBot` and the expiry collection each call `tag_directory.withdraw(arn, withdrawal_for(..))`, with an explicit comment stating WHY: "the member serving the next tagging call may be a sibling that cannot read this store, and would otherwise take the ARN at its word and report a deleted resource as a live, untagged one".

But no create writes anything about EXISTENCE into the same directory. The only directory write a create makes is `crate::state::write_create_time_tags`, which writes the create-time tag pairs and, for a caller-derived ARN, RELEASES an earlier withdrawal (`directory.readmit`). Nothing in this crate ever calls `ChimeTagDirectory::publish_live_resource` — the counterpart that directory documents as "what the member OWNING a resource type calls from its create" — nor `release_live_resource` on delete.

Consequence: five of the six Chime members bind the generic `/tags` routes identically (this crate's own `service.rs` says so), and a member serving one of them cannot read this store. For an `arn:…:chime:<region>:<acct>:app-instance/<id>`, `…/user/<id>` or `…/bot/<id>` that this service NEVER created, that sibling passes `own_resource_exists = None` into `addresses_taggable_resource`, which is `own_resource_exists.unwrap_or(true)` — the ARN is taken at its word — and `withdrawn_refusal` finds neither a withdrawal (there was no delete) nor a published live-set for the `app-instance` type (this crate never publishes one). So the sibling SERVES the call: `TagResource` stores tags under an ARN no app instance, user or bot was ever created at, and `ListTagsForResource` answers 200 with an empty `Tags` list. The same ARN addressed at this service's own endpoint is refused — `tagging_arn_refusal` reads `store.taggable()` → `resource_exists` → false → the `NotFound` refusal. One ARN, two opposite verdicts, decided by which family member the request reached.

Only the never-created case diverges; the deleted case is already covered by the withdrawals. Adding the create-side publication (and the delete-side release) changes none of THIS service's own answers, because `tagging_arn_refusal` short-circuits own-space ARNs from this store before the shared directory is consulted.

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
///   * the ARN's resource TYPE is PUBLISHED and the ARN is not among its live ones
///     ([`Self::publish_live_resource`]) — which is the only way a member serving the call
///     can tell an ARN of a type it does not own and never held from one of a type whose
///     owner holds nothing under it.
```

This crate performs the DELETE half — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/delete_app_instance_user.rs:230-238:
```
// The ARN is WITHDRAWN rather than merely forgotten — the record carries the class,
// the `Code` and the wording this service refuses a tagging call naming it with —
// because the member serving the next tagging call may be a sibling that cannot read
// this store, and would otherwise take the ARN at its word and report a deleted
// resource as a live, untagged one.
let withdrawal = crate::state::withdrawal_for(&state, &input.app_instance_user_arn);
tag_directory
    .lock()
    .withdraw(&input.app_instance_user_arn, withdrawal);
```

But the CREATE half is absent — src/state/tagging_arn.rs:251-274 is everything a create writes to that directory:
```
pub fn write_create_time_tags<R: FnOnce()>(
...
        match write_tags(&mut directory, resource_arn, pairs) {
            Ok(()) => {
                if minted == MintedArn::FromCallerIdentifiers {
                    let _readmitted = directory.readmit(resource_arn);
                }
                return Ok(());
            }
```
and src/ops/create_app_instance.rs:285-302 / create_app_instance_user.rs:342-357 / create_app_instance_bot.rs:326-338 are the only three call sites. A repo-wide grep for `publish_live_resource|release_live_resource` matches only services/common/src/chime_tags.rs and the voice-connector service (services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/ops/create_voice_connector.rs:250, .../delete_voice_connector.rs:224); this crate matches neither symbol.

That the call is reachable at a sibling — this crate's own src/service.rs:152-155:
```
// family's declared owner of the generic `/tags` space five of the six bind
// identically, which it can serve for ANY member's resource because the tags live
// in the family's shared ARN-keyed directory rather than in this service's own
// state — see `chime_family`.
```
and what such a sibling then decides for an `app-instance` ARN — services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs:907-914:
```
match ::service_common::arn::resource_id_of_type(arn, VOICE_CONNECTOR_RESOURCE_TYPE) {
    Some(voice_connector_id) => ...,
    // Another member's resource type: the form rule above already answered that it
    // is one the family tags.
    None => true,
```
fed into services/common/src/chime_tags.rs:509-512:
```
pub fn addresses_taggable_resource(resource_arn: &str, own_resource_exists: Option<bool>) -> bool {
    crate::arn::is_resource_arn_of(resource_arn, CHIME_ARN_NAMESPACE)
        && own_resource_exists.unwrap_or(true)
}
```
against what THIS service answers for the same ARN — src/state/tagging_arn.rs:419-422:
```
let unresolved = (!store.taggable(resource_arn)).then(|| store.unresolved_arn(resource_arn));
if let Some(unresolved) = unresolved {
    return Some(unresolved_tagging_refusal(unresolved, resource_arn));
}
```

Test coverage: tests/all/resource_tagging.rs:946 ("RULE: WHOSE store resolves a tagging call's `ResourceARN` is settled by the resource TYPE and child SEGMENT its resource path names…") and :544 ("RULE: a tagging call that names a resource of this service that does not exist is …") both drive the call through THIS service's own emulator only; no test exercises a never-created `app-instance/…` ARN against another family member serving the same `/tags` route, which is the uncovered case.

## Steps to Reproduce

1. Start the emulator with both `service-com-amazonaws-chimesdkidentity-chimeidentityservice` and another Chime member that binds the shared `/tags` routes mounted (e.g. `service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice`, endpoint prefix `voice-chime`).
2. `POST /app-instances` at the `identity-chime` endpoint and note the shape of the returned `AppInstanceArn`: `arn:aws:chime:<region>:<account>:app-instance/<uuid>`.
3. Build an ARN of that exact shape whose `<uuid>` is one no create ever minted, e.g. `arn:aws:chime:us-east-1:000000000000:app-instance/00000000-0000-4000-8000-000000000000` (or `…/user/never-created` under a live instance).
4. Send `GET /tags?arn=<that ARN>` signed for `chime` and addressed at the `voice-chime` endpoint, so the voice member serves the call.
5. Observe HTTP 200 with an empty `Tags` list: the sibling passed `own_resource_exists = None`, `addresses_taggable_resource` returned true via `unwrap_or(true)`, and `withdrawn_refusal` found no published live-set for the `app-instance` type because no create here ever published one.
6. Send the same `GET /tags?arn=<that ARN>` at the `identity-chime` endpoint and observe the modelled `BadRequestException` with `Code: NotFound` — one ARN, two opposite verdicts.
7. Repeat step 4 with `POST /tags?operation=tag-resource` for the same non-existent ARN at `voice-chime`: the call is accepted (204) and tags are stored under the ARN of an app instance that never existed, which no later delete of this service withdraws.
