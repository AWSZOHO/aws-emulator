Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Commit: ad3f03f56cf5379c2cdc5fa135e370c487b162ca

# The AccessDeniedException Message bypasses the crate's one message fit and exceeds the modelled ErrorMessage @length 0..256

_Filed: 2026-12-15T06:33:26Z_
_Operation: ListSnapshotBlocks | Class: error-response_

> _Note: this issue was identified against the code base at commit `ad3f03f56cf5379c2cdc5fa135e370c487b162ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every snapshot-addressing operation of this crate refuses an unauthorized caller with `AccessDeniedException`, whose `Message` is built in `src/service/authorization.rs` straight from `service_common::iam_authorization::not_authorized_by_identity_policy(...)` and handed to the modelled error untouched. That sentence is worded around values the REQUEST carried — the snapshot id out of the URI label and the Region out of the caller's own SigV4 credential scope, both interpolated into the resource ARN by `snapshot_arn` — yet it never passes through `crate::state::fitted_message`, the crate's single renderer for exactly this case.

The result already overflows the modelled bound for a completely ordinary principal. With the crate's own test fixtures (`tests/all/identity_authorization.rs`: role `ebs-direct-api-writer`, session `deny-test`, Region `us-east-1`, a 17-hex snapshot id) the default-deny refusal of `ebs:ListSnapshotBlocks` renders as

    User: arn:aws:sts::000000000000:assumed-role/ebs-direct-api-writer/deny-test is not authorized to perform: ebs:ListSnapshotBlocks on resource: arn:aws:ec2:us-east-1::snapshot/snap-<17 hex> because no identity-based policy allows the ebs:ListSnapshotBlocks action

= 271 characters, against `ErrorMessage`'s modelled maximum of 256. The same arithmetic overflows for `ebs:ListChangedBlocks` (269), `ebs:GetSnapshotBlock` / `ebs:PutSnapshotBlock` / `ebs:CompleteSnapshot` (267 each); only `StartSnapshot`, which is judged against the shorter collection ARN, stays inside. Worse, the Region half of the resource ARN comes from `request_region(ctx)`, which reads the credential scope of the caller's own `Authorization` header and holds it to no bound at all, so the sentence is unbounded in length, not merely 15 characters over.

The crate already states the rule this path breaks and already states the ONE exemption to it — a relayed dependency sentence — and an IAM decision taken in-process by `service_common::iam_authorization` is not that: there is no dependency call, no relayed exception class and no `caught_exception_message` envelope.

## Evidence

The rule, stated in this crate:

- `services/service-com-amazonaws-ebs-ebs/src/state.rs:888-893`:
  "/// The `@length` maximum of `ErrorMessage`, the shape EVERY modelled error's `Message`
  /// member targets (`smithy_query(query=\"shape\",shape=\"com.amazonaws.ebs#ErrorMessage\")`
  /// reports `@length` 0..256; `ValidationException$Message`,
  /// `ResourceNotFoundException$Message` and each sibling target that shape). ...
  pub const ERROR_MESSAGE_MAX_LENGTH: usize = 256;"

- `services/service-com-amazonaws-ebs-ebs/src/state.rs:918-923`:
  "/// Needed because an echoed member's own bound does not bound the sentence that carries
  /// it ... So
  /// the fit happens here, once, for every refusal this service words around a request value."

- The one stated exemption, `services/service-com-amazonaws-ebs-ebs/src/state/kms_reference.rs:155-159`:
  "/// The dependency's own sentence is relayed WHOLE, held to nothing ... which is a bound AWS does not hold a relayed
  /// dependency refusal to. Only a sentence this service WORDS itself around a caller-supplied
  /// value is fitted to that bound ([`crate::state::fitted_message`])."

The code that breaks it:

- `services/service-com-amazonaws-ebs-ebs/src/service/authorization.rs:162-169`:
  "for resource in resources {
       if let Some(message) = caller.refusal(&action, resource) {
           return Err(AccessDeniedException {
               message: Some(message),
               reason: UNAUTHORIZED_ACCOUNT.to_string(),
           });" — no `fitted_message`, no bound.

- `services/service-com-amazonaws-ebs-ebs/src/service/authorization.rs:271-273`:
  "Some(iam::not_authorized_by_identity_policy(
       &self.arn, action, resource, &reason,
   ))"

- The sentence it produces, `services/common/src/iam_authorization.rs:1179-1181` and `:1305-1307`:
  "format!(\"User: {principal} is not authorized to perform: {action} on resource: {resource}\")"
  "format!(\"because no identity-based policy allows the {action} action\")"

- The request values interpolated into it, e.g. `services/service-com-amazonaws-ebs-ebs/src/ops/list_snapshot_blocks.rs:183-192`:
  "let region = crate::state::kms_reference::request_region(ctx);
   crate::service::authorization::authorize(... &[crate::service::authorization::snapshot_arn(&region, &input.snapshot_id)] ...)"
  with `snapshot_arn` = `format!("arn:aws:ec2:{region}::snapshot/{snapshot_id}")` (`src/service/authorization.rs:119-121`), and `region` read unbounded off the caller's header (`src/state/kms_reference.rs:73-76`: "::emulator_server::sigv4_credential_scope(&ctx.parts().headers).map_or_else(|| DEFAULT_REGION.to_string(), |scope| scope.region)").

The Smithy bound: `smithy_query(query="shape", shape="com.amazonaws.ebs#AccessDeniedException")` reports `"Message": {"target": "ErrorMessage", "length": {"min": 0, "max": 256}}`.

Test coverage: `services/service-com-amazonaws-ebs-ebs/tests/all/identity_authorization.rs:457-492` asserts the refusal `Message` byte-for-byte via `denial(principal, action, resource, refusal)` and never asserts its length — unlike the sibling suite `tests/all/refusal_messages_fit_the_modelled_length.rs:84-89`, which asserts `message.chars().count() <= ERROR_MESSAGE_MAX_LENGTH` for every sentence this service words around a request value, and `tests/all/judged_header_members_keep_their_modelled_form.rs:313-321`, which asserts the same bound for `PutSnapshotBlock`'s algorithm refusal. So the authorization sentence is the one refusal this crate words that no suite holds to the bound its own `ERROR_MESSAGE_MAX_LENGTH` declares.

## Steps to Reproduce

1. Mount the emulator with the ebs, iam and sts services on one engine (as `tests/all/identity_authorization.rs` does).
2. Create an IAM role named `ebs-direct-api-writer` carrying an inline policy that does NOT allow `ebs:ListSnapshotBlocks`, and mint an assumed-role session named `deny-test` for it, so the request's principal ARN is `arn:aws:sts::<account>:assumed-role/ebs-direct-api-writer/deny-test`.
3. Create and complete a snapshot (POST /snapshots, PUT a 524288-byte block, POST /snapshots/completion/{snap}) so a 17-hex snapshot id exists.
4. Signing with the session's access key id for Region us-east-1, call GET /snapshots/{snap}/blocks.
5. Observe HTTP 403 `AccessDeniedException`; measure the `Message`: 271 characters, past the 256 the modelled `ErrorMessage` the member targets allows, and past the `ERROR_MESSAGE_MAX_LENGTH` this crate declares for it.
6. Repeat with the same request signed for a credential scope whose Region segment is 500 characters: the Region is interpolated into the resource ARN unchecked, so the `Message` grows without bound.
