Issue-Source: trace-sweep-divergence
Issue-Trace: pinpoint-sms-voice-v2-phone-pool-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pinpoint-sms-voice-v2-phone-pool-lifecycle
Issue-Shape-Id: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Key: pinpoint-sms-voice-v2|UpdatePool|4xx->4xx|$.Fields[*].Message
Issue-Finder-Service: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Trace-Services: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Commit: d1824a07c56d000b253f8081453ed4ac7ee5063b

# UpdatePool two-way refusal reports prose in ValidationExceptionField.Message instead of the MEMBER_IS_INVALID code

> _Note: this issue was identified against the code base at commit `d1824a07c56d000b253f8081453ed4ac7ee5063b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePool

## Description
Cause 1 of 1: UpdatePool's two-way-channel precondition refusal carries the wrong text in `Fields[0].Message` of its ValidationException (fixture `pinpoint-sms-voice-v2-phone-pool-lifecycle`, step `task#5`).

AWS: a request that would leave `TwoWayEnabled` or `SelfManagedOptOutsEnabled` on while no two-way channel is named is refused with HTTP 400 `ValidationException`. Smithy: `UpdatePool` errors include `ValidationException` (httpError 400); `ValidationException` has members `Message`, `Reason` (`ValidationExceptionReason`, whose values include `TWO_WAY_NOT_ENABLED`) and `Fields` (`ValidationExceptionFieldList` of `ValidationExceptionField {Name, Message}` — both required, both plain `String`, with no modeled text). The model does not state the text of a `Fields[].Message`, so the requirement here is recorded behavior only: the recorded AWS response puts a fixed, invariant CODE in that member — `MEMBER_IS_INVALID` — and the per-request information goes in the sibling `Name` member (the offending request member, lower-camel: `twoWayChannelArn`) and in the exception's own `Message`/`Reason`. `MEMBER_IS_INVALID` is entirely fixed text: it has no variable part taken from the request or from state.

Emulator: the same refusal is returned with the correct status (400) and the correct `Fields[0].Name`, but `Fields[0].Message` is the English sentence `Member is required while two way messaging or self-managed opt-outs are enabled` instead of `MEMBER_IS_INVALID`. Replay reports, on `$.Fields[0].Message`: value_mismatch (expected 'MEMBER_IS_INVALID', got 'Member is required while two way messaging or self-managed opt-outs are enabled'); expected status 400, actual status 400, so only the field text diverges.

Why: `ValidationExceptionField.Message` is the machine-readable per-field code clients switch on when they map a field-level validation failure back onto their own form or request builder. A client that compares it to `MEMBER_IS_INVALID`, or that keys a lookup table off it, matches nothing against the emulator and either falls through to a generic 'unknown validation failure' path or misclassifies a well-understood precondition as an unexpected error — while prose that AWS never emits also defeats any log/alarm matching on that code.

Fix: the UpdatePool handler's validation refusal — the constant it puts into the `ValidationExceptionField.Message` it builds for the two-way-channel precondition — must emit the fixed code AWS emits rather than a human-readable requirement sentence; the sentence belongs (if anywhere) in the exception's top-level `Message`. If other operations of this service build `Fields` entries the same way, the same code-vs-prose choice applies to them.

Traces: fixture `pinpoint-sms-voice-v2-phone-pool-lifecycle`, step `task#5` (divergence_key `service=pinpoint-sms-voice-v2|UpdatePool|status=400->400|keys=$.Fields[0].Message`).

Note: the open issue `20261212T215740Z-pinpoint-sms-voice-v2-updatepool-stub.md` ('Implement pinpoint-sms-voice-v2 UpdatePool: unimplemented scaffold stub') does NOT cover this — UpdatePool is now implemented and answers a real modeled 400 here, and that issue is scoped to the 501 scaffold refusal and carries no replay key for this fixture step.

## Evidence
Fixture `pinpoint-sms-voice-v2-phone-pool-lifecycle`, step `task#5`, operation UpdatePool, verdict mismatch.

Expected (recorded AWS): HTTP 400 ValidationException with `Fields[0].Name` = the offending request member (`twoWayChannelArn`) and `Fields[0].Message` = `MEMBER_IS_INVALID` (fixed text, no variable part).

Actual (emulator): HTTP 400 ValidationException, `Fields[0].Name` matches, but `Fields[0].Message` = `Member is required while two way messaging or self-managed opt-outs are enabled`.

Replay detail: `$.Fields[0].Message: value_mismatch (expected 'MEMBER_IS_INVALID', got 'Member is required while two way messaging or self-managed opt-outs are enabled')`. Status matched at 400 on both sides; the divergence is confined to that one JSON path. Source of the emulator's text: the `TWO_WAY_CHANNEL_REQUIREMENT` constant used for the `ValidationExceptionField.message` in `services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/src/ops/update_pool.rs` (constant declared at lines 141-143, used at line 300).

## Steps to Reproduce
1. Boot the emulator and replay fixture `pinpoint-sms-voice-v2-phone-pool-lifecycle`.
2. At step `task#5`, UpdatePool is called on an existing pool in a way that would leave two-way messaging / self-managed opt-outs enabled with no two-way channel named by the request or the stored pool.
3. Observe the HTTP 400 ValidationException body and inspect `$.Fields[0].Message`.
4. Expected `MEMBER_IS_INVALID`; the emulator returns the sentence `Member is required while two way messaging or self-managed opt-outs are enabled`.
