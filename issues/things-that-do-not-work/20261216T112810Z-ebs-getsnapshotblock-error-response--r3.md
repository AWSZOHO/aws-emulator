Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Commit: 669cfd2c660a6198cc4f8a9f34b79112bb63f207

# GetSnapshotBlock's blockToken constraint report bypasses the crate's message fit, so the Message runs past ErrorMessage @length 0..256

_Filed: 2026-12-16T11:28:10Z_
_Operation: GetSnapshotBlock | Class: error-response_

> _Note: this issue was identified against the code base at commit `669cfd2c660a6198cc4f8a9f34b79112bb63f207`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetSnapshotBlock` takes `BlockToken` off the request boundary (`skip_validation = ["BlockToken"]`) and re-judges it in the framework's own constraint walk, then hands the resulting envelope STRAIGHT into the service's MODELLED `ValidationException$Message`. That member targets `com.amazonaws.ebs#ErrorMessage`, which the model constrains to `@length` 0..256 — and nothing on this path holds the envelope to it.

The overrun is reachable with input the model admits. `BlockToken` is itself `@length` 0..256, so a 257-character `blockToken` is a value a client can send; the framework echoes the rejected value up to `MAX_ECHOED_VALUE = 256` characters, appends `"... [<n> bytes]"`, and wraps it in the clause/envelope fixed text (`1 validation error detected: Value '…' at 'blockToken' failed to satisfy constraint: Member must have length less than or equal to 256`), which adds roughly 150 characters on top. One clause alone therefore renders a `Message` of about 403 characters. `envelope()` caps nothing, and a token that breaks BOTH the enforced expression and the length maximum joins two such clauses with `"; "`.

This is the crate contradicting its own stated rule, in the same operation and about the same member: `GetSnapshotBlock`'s OTHER refusal of a `blockToken` (`INVALID_BLOCK_TOKEN`, `invalid_block_token_message`) goes through `crate::state::fitted_message`, whose doc names `BlockToken` as the very reason the fit exists, and a test pins that path at <= 256 characters. The `INVALID_PARAMETER_VALUE` constraint-report path beside it applies no fit at all.

This is NOT the gap the fixed issue 20261123T040440Z-ebs-getsnapshotblock-error-response--r2 closed: that one was the `INVALID_BLOCK_TOKEN` sentence, which now goes through `fitted_message`. It is also not covered by the open CompleteSnapshot/PutSnapshotBlock issues, which name only those two operations' `skip_validation` HEADER members; this is a `@httpQuery` member judged by a different function in a different file, and 20261215T235814Z-ebs-completesnapshot-error-response--r2 explicitly scopes itself to CompleteSnapshot (noting only PutSnapshotBlock as a sibling).

## Evidence

The modelled bound — `smithy_query(query="shape",shape="com.amazonaws.ebs#ValidationException")` reports:
  `"Message": {"target": "ErrorMessage", "length": {"min": 0, "max": 256}}`

The member is taken off the boundary — `services/service-com-amazonaws-ebs-ebs/src/ops/types/get_snapshot_block_types.rs:33`:
  `    skip_validation = ["BlockToken"]`

The code that breaks the rule — `services/service-com-amazonaws-ebs-ebs/src/ops/get_snapshot_block.rs:210-212`:
```
        if let Some(message) = block_token_refusal(&input.block_token) {
            return Err(validation("INVALID_PARAMETER_VALUE", message));
        }
```
`services/service-com-amazonaws-ebs-ebs/src/ops/get_snapshot_block.rs:311-316`:
```
fn block_token_refusal(block_token: &str) -> Option<String> {
    let mut validator = ValidatingSerializer::new();
    // Infallible: the validator accumulates violations instead of failing.
    let _ = validator.write_string(&BLOCK_TOKEN_SCHEMA, block_token);
    ::aws_smithy_schema_server::envelope(&validator.into_violations())
}
```
`services/service-com-amazonaws-ebs-ebs/src/ops/get_snapshot_block.rs:331-337` — the envelope goes out whole, in the modelled member:
```
fn validation(reason: &str, message: String) -> GetSnapshotBlockError {
    GetSnapshotBlockErrorModeled::ValidationException(ValidationException {
        message: Some(message),
        reason: Some(reason.to_string()),
    })
    .into()
}
```

The crate's OWN rule, which names this very member — `services/service-com-amazonaws-ebs-ebs/src/state.rs:918-923`:
  "/// Needed because an echoed member's own bound does not bound the sentence that carries
   /// it: a member whose maximum is as large as the message member's (`BlockToken` is
   /// `@length` 0..256, exactly the maximum of the `Message` echoing it) leaves no room for
   /// the fixed text, and a header member whose constraints an operation takes off the
   /// request boundary has no enforced bound at all by the time a refusal names its value. So
   /// the fit happens here, once, for every refusal this service words around a request value."
and `services/service-com-amazonaws-ebs-ebs/src/state.rs:888-893`: "pub const ERROR_MESSAGE_MAX_LENGTH: usize = 256;"

The SIBLING path in the SAME operation that DOES apply the fit — `services/service-com-amazonaws-ebs-ebs/src/state.rs:1015-1024`:
  "/// The token is echoed through [`fitted_message`]: `BlockToken` is `@length` 0..256, which
   /// is the whole budget the `Message` member carrying this sentence has, so a token at its
   /// own maximum is elided to leave room for the sentence."
```
pub fn invalid_block_token_message(block_token: &str) -> String {
    fitted_message(&[
        MessagePart::Fixed("The block token "),
        MessagePart::Echoed(block_token),
        MessagePart::Fixed(" is invalid."),
    ])
}
```

What the envelope can grow to (framework, citable) — `vendor/smithy-schema-server/src/constraints.rs:406`:
  `const MAX_ECHOED_VALUE: usize = 256;`
`vendor/smithy-schema-server/src/constraints.rs:417-427`:
```
fn echoed(value: &str) -> std::borrow::Cow<'_, str> {
    if value.len() <= MAX_ECHOED_VALUE { return std::borrow::Cow::Borrowed(value); }
    ...
    std::borrow::Cow::Owned(format!("{}... [{} bytes]", &value[..end], value.len()))
}
```
`vendor/smithy-schema-server/src/constraints.rs:1401-1416` — no ceiling on the joined envelope:
```
pub fn envelope(violations: &[Violation]) -> Option<String> {
    match violations.len() {
        0 => None,
        1 => Some(format!("1 validation error detected: {}", violations[0].message())),
        n => { let clauses: Vec<String> = violations.iter().map(Violation::message).collect();
               Some(format!("{n} validation errors detected: {}", clauses.join("; "))) }
```

Test coverage — the two halves of the inconsistency are both pinned today:
- The over-long message is pinned WITHOUT any length assertion: `services/service-com-amazonaws-ebs-ebs/tests/all/response_bodies_and_refusals.rs:1429` `let over_long_token = "A".repeat(BLOCK_TOKEN_MAX_LENGTH + 1);` and `:1459-1468` the row "GetSnapshotBlock with a blockToken one character past the modelled maximum" asserting `constraint_report(&[clause(&echoed(&over_long_token), "blockToken", &max_length_requirement(BLOCK_TOKEN_MAX_LENGTH))])`. That suite's stated rule (`:1397-1404`) is about WHICH error shape carries the refusal and whether it carries a `Reason` — it states no reason for the length.
- The opposite bound is asserted for the same member's other refusal: `services/service-com-amazonaws-ebs-ebs/tests/all/refusal_messages_fit_the_modelled_length.rs:96-99` "RULE: the `INVALID_BLOCK_TOKEN` refusal `GetSnapshotBlock` words for a well-formed token that names no block fits `ErrorMessage`'s `@length` maximum, whatever the token's own length is", enforced at `:84-89` `assert!(message.chars().count() <= ERROR_MESSAGE_MAX_LENGTH, ...)`.

## Steps to Reproduce

1. Mount the ebs service and POST /snapshots with {"VolumeSize": 1} to mint a pending snapshot.
2. PUT /snapshots/{snap}/blocks/0 with a 524288-byte payload, x-amz-Data-Length: 524288, x-amz-Checksum-Algorithm: SHA256 and the block's Base64 SHA256 checksum, then POST /snapshots/completion/{snap} with x-amz-ChangedBlocksCount: 1 and repeat it once so the snapshot reads back `completed`.
3. GET /snapshots/{snap}/blocks/0?blockToken=<257 repetitions of 'A'> — a value the modelled BlockToken @length 0..256 does not admit, so the handler's own walk (get_snapshot_block.rs:311-316) reports it.
4. Observe HTTP 400 ValidationException with Reason INVALID_PARAMETER_VALUE and measure Message: it renders `1 validation error detected: Value '<256 A's>... [257 bytes]' at 'blockToken' failed to satisfy constraint: Member must have length less than or equal to 256` — about 403 characters.
5. Compare with com.amazonaws.ebs#ErrorMessage @length 0..256 (the shape ValidationException$Message targets), and with the SAME operation's other blockToken refusal: GET the same block with a well-formed 256-character token the service never minted, which answers Reason INVALID_BLOCK_TOKEN and a Message held to 256 characters by crate::state::fitted_message (pinned by tests/all/refusal_messages_fit_the_modelled_length.rs:84-89).
6. Repeat with blockToken=<300 characters containing '!'> to see two clauses joined by "; ", pushing the Message further still.
