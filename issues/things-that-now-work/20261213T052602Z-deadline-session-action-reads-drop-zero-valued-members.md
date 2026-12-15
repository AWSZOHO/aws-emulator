Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-session-action-assigned-and-reported
Issue-Step: task#26
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-session-action-assigned-and-reported
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetSessionAction|2xx->2xx|$.processExitCode
Issue-Key: deadline|GetSessionAction|2xx->2xx|$.progressPercent
Issue-Key: deadline|ListSessionActions|2xx->2xx|$.sessionActions[*].progressPercent
Issue-Key: deadline|GetSessionAction|2xx->2xx|$.endedAt
Issue-Key: deadline|GetSessionAction|2xx->2xx|$.startedAt
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: ff69e1d639a7a019e1ae6e0bd3930e01bb4ca636

# deadline session action reads drop zero-valued members and lose timestamp milliseconds

> _Note: this issue was identified against the code base at commit `ff69e1d639a7a019e1ae6e0bd3930e01bb4ca636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSessionAction

## Description
Three causes in deadline's session-action serializer: numeric members whose value is zero are omitted from the reply on both the single read and the list read, and date-time members are rendered without the fractional-second component. This bundle has 3 causes and all 3 must be closed.

Cause 1 of 3: GetSessionAction omits progressPercent and processExitCode when their value is zero.
AWS: Smithy: GetSessionActionResponse.progressPercent targets SessionActionProgressPercent (float, @range min 0 max 100) and .processExitCode targets ProcessExitCode (integer, @range -2147483648..2147483647). Neither is @required and neither has a default, but both are present with their real value once a worker has reported them; the recording shows a reported, completed action carrying progressPercent 0.0 and processExitCode 0. Zero is a meaningful value for both members (0% progress, exit code 0 = success), so AWS serializes it rather than treating it as absent.
Emulator: returns 200 but omits both members from the JSON body — progressPercent missing (expected 0.0, got None) and processExitCode missing (expected 0, got None).
Why: a client cannot distinguish "not reported" from "reported as zero". An exit code of 0 is how a client decides the task process succeeded; omitting it makes a successful run look unreported, and SDK readers surface it as null/None so success checks and progress displays take the wrong branch.
Fix: the GetSessionAction serializer — emit the modeled numeric members whenever the underlying state holds a value, instead of suppressing falsy/zero values.
Traces: deadline-session-action-assigned-and-reported#task#26.

Cause 2 of 3: ListSessionActions omits the same zero-valued progressPercent in each summary.
AWS: Smithy: SessionActionSummary.progressPercent targets SessionActionProgressPercent (float, @range 0..100) and is documented "The completion percentage for the session action." The recorded list reply carries sessionActions[0].progressPercent = 0.0 for the action reported with zero progress.
Emulator: returns 200 with sessionActions[0].progressPercent missing (expected 0.0, got None).
Why: same defect on the list path, so a client paging a job's session actions sees no progress figure at all for any action at 0%; a progress aggregation over the list silently skips those entries rather than counting them as zero.
Fix: the ListSessionActions serializer for SessionActionSummary — same zero-suppression removal as cause 1.
Traces: deadline-session-action-assigned-and-reported#task#25.

Cause 3 of 3: session-action date-time members are serialized without the fractional-second component.
AWS: Smithy: GetSessionActionResponse.startedAt targets StartedAt and .endedAt targets EndedAt, both timestamps with @timestampFormat("date-time") (RFC 3339). The recording shows deadline rendering these as RFC 3339 UTC with exactly three fractional digits and a Z suffix — i.e. YYYY-MM-DDTHH:MM:SS.sssZ, with the millisecond component always written even when it is .000. The date, time and value itself come from the recorded session state; the requirement here is only the format.
Emulator: drops the fractional part whenever it is zero, rendering YYYY-MM-DDTHH:MM:SSZ — for the same instants the reply carried '2026-12-01T10:00:00Z' and '2026-12-01T10:00:05Z' where AWS wrote '2026-12-01T10:00:00.000Z' and '2026-12-01T10:00:05.000Z'. (Elsewhere the same serializer emits six fractional digits, so the fractional width is not fixed at three either.)
Why: clients and recorded-response comparators that parse or string-compare deadline timestamps against the documented date-time rendering mis-handle the shortened form; any client re-emitting the value, hashing it, or asserting on the API's timestamp shape sees a format AWS never produces.
Fix: the deadline timestamp serializer used by the session-action responses — render @timestampFormat date-time members as RFC 3339 UTC with a fixed three-digit fractional second, unconditionally.
Traces: deadline-session-action-assigned-and-reported#task#29.

Not covered by the open issues "deadline job state never settles after a reported session action completes" (20261212T082448Z) or "deadline list replies omit modeled members and serve a wrong metered-product catalog" (20261212T082448Z): the replay reports these three clusters with no owning issue. The related createdAt/updatedAt precision mismatches on GetJob/ListJobs are already owned by existing issues and are not re-filed here, but cause 3's fix is the same serializer.

## Evidence
Cause 1 — deadline-session-action-assigned-and-reported#task#26 (GetSessionAction): status 200 both sides; $.progressPercent missing (expected 0.0, got None); $.processExitCode missing (expected 0, got None).
Cause 2 — #task#25 (ListSessionActions): status 200 both sides; $.sessionActions[0].progressPercent missing (expected 0.0, got None).
Cause 3 — #task#29 (GetSessionAction): status 200 both sides; $.startedAt value_mismatch (expected '2026-12-01T10:00:00.000Z', got '2026-12-01T10:00:00Z'); $.endedAt value_mismatch (expected '2026-12-01T10:00:05.000Z', got '2026-12-01T10:00:05Z').

## Steps to Reproduce
1. Replay fixture deadline-session-action-assigned-and-reported. At task#25 call ListSessionActions for the job whose action was reported with 0% progress and observe sessionActions[0].progressPercent absent rather than 0.0.
2. At task#26 call GetSessionAction for that action and observe progressPercent and processExitCode absent rather than 0.0 and 0.
3. At task#29 call GetSessionAction after the action is reported with whole-second start/end instants and observe startedAt/endedAt rendered as ...T10:00:00Z instead of ...T10:00:00.000Z.
