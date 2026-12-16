Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-queue-budget-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-queue-budget-lifecycle
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetBudget|2xx->2xx|$.schedule.fixed.endTime
Issue-Key: deadline|GetBudget|2xx->2xx|$.schedule.fixed.startTime
Issue-Related: 20261209T202154Z-deadline-budget-actions-ordering-action-defaults-and-delete.md
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 2a20f83e32fec589daf360f3642fca417d01704f

# deadline GetBudget response serialization diverges on schedule timestamps and action list shape

> _Note: this issue was identified against the code base at commit `2a20f83e32fec589daf360f3642fca417d01704f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBudget

## Description
Two failing clusters on GetBudget in the budget lifecycle fixture, both caused by how the GetBudget response is serialized. BOTH must be closed.

These two clusters are NOT covered by the open issue 20261209T202154Z-deadline-budget-actions-ordering-action-defaults-and-delete.md: that issue's replay keys cover only the `$.actions[*]`/`$.arn`/delete-semantics keys and do not carry the `$.schedule.fixed.startTime` / `$.schedule.fixed.endTime` keys these clusters now diverge on, so the replay report leaves both clusters unowned. Note also that that issue states AWS orders budget actions by thresholdPercentage ASCENDING; the recordings show the opposite (see Cause 1), so fixing to ascending would not make these steps pass.

Cause 1 of 2: GetBudget on a freshly created budget serializes the fixed schedule's timestamps with a forced millisecond fraction, returns the action list in creation order, and omits the default description of an action created without one.
AWS: Smithy: GetBudget output member `schedule` -> BudgetSchedule union -> FixedBudgetSchedule.startTime/endTime (target StartsAt/EndsAt, required, @timestampFormat date-time). A date-time timestamp is RFC 3339, and the fractional-seconds part is emitted only when the instant actually has a sub-second component - a whole-second instant serializes as `2026-12-17T00:00:00Z`, with no `.000`. The recording confirms this on the same response: `createdAt`, which does carry a sub-second component, is serialized with its fraction, while the whole-second `schedule.fixed.startTime`/`endTime` are serialized without one. Smithy: GetBudget output member `actions` -> ResponseBudgetActionList (required, @length 0..10) of ResponseBudgetAction {type (required), thresholdPercentage (required, @range 0..100), description (Description, @length 0..100, sensitive)}. Recorded behavior only for the ordering and the description default: the recorded response lists the actions by thresholdPercentage DESCENDING (the 100% action at index 0, the 80% action at index 1) and gives every action a `description` member, the empty string for an action created without one.
Emulator: serializes `schedule.fixed.startTime` as `2026-12-17T00:00:00.000Z` and `schedule.fixed.endTime` as `2027-01-16T00:00:00.000Z` - a `.000` fraction AWS does not emit for a whole-second instant; returns the actions in creation order (80% action at index 0, 100% action at index 1 - the reverse of the recorded order); and emits the 100% action with no `description` member at all.
Why: a client that compares or round-trips the schedule's timestamp strings (idempotency keys, cache keys, request signing of an echoed value, strict RFC 3339 parsers that reject or re-render the fraction) sees a value AWS never produces for a whole-second schedule boundary. A client rendering the budget's escalation ladder shows the thresholds in the wrong order, and code reading `action['description']` raises KeyError on an action created without a description instead of reading the empty string.
Fix: GetBudget's response serializer - the timestamp serializer used for FixedBudgetSchedule.startTime/endTime (emit the date-time fraction only when the instant has a non-zero sub-second part, as the serializer already does correctly for createdAt), plus the budget-actions serializer (order by thresholdPercentage descending and materialize ResponseBudgetAction.description as "" when the stored action has none).
Traces: deadline-queue-budget-lifecycle#task#4.

Cause 2 of 2: the same two serializer defects on GetBudget after UpdateBudget added an action.
AWS: an action supplied through UpdateBudget's actionsToAdd without a description is read back by GetBudget with `description` present and equal to the empty string, and the fixed schedule's whole-second startTime/endTime are again serialized without a fractional-seconds part (`2026-12-17T00:00:00Z`, `2027-02-15T00:00:00Z`).
Emulator: returns the added 95% action with no `description` member, and serializes the schedule's startTime/endTime as `2026-12-17T00:00:00.000Z` and `2027-02-15T00:00:00.000Z`.
Why: as cause 1 - the read-back of an action added through UpdateBudget is not shaped like AWS's, so a client that creates and then verifies a budget action cannot read its description, and the schedule timestamps still differ textually from AWS's.
Fix: the same GetBudget serializer paths, applied to actions that reached state through UpdateBudget's actionsToAdd.
Traces: deadline-queue-budget-lifecycle#task#8.

## Evidence
Cause 1 - deadline-queue-budget-lifecycle#task#4 (GetBudget, expected 200, got 200):
  $.actions[0]: expected {'type': 'STOP_SCHEDULING_AND_CANCEL_TASKS', 'thresholdPercentage': 100.0, 'description': ''}, got {'type': 'STOP_SCHEDULING_AND_COMPLETE_TASKS', 'thresholdPercentage': 80.0, 'description': 'finish running work'}
  $.actions[1]: expected {'type': 'STOP_SCHEDULING_AND_COMPLETE_TASKS', 'thresholdPercentage': 80.0, 'description': 'finish running work'}, got {'type': 'STOP_SCHEDULING_AND_CANCEL_TASKS', 'thresholdPercentage': 100.0} - i.e. the two actions are transposed and the CANCEL action has no 'description' member
  $.schedule.fixed.startTime: expected '2026-12-17T00:00:00Z', got '2026-12-17T00:00:00.000Z'
  $.schedule.fixed.endTime: expected '2027-01-16T00:00:00Z', got '2027-01-16T00:00:00.000Z'
  (Same response, not diverging: createdAt/updatedAt, which DO carry a sub-second component and are serialized with their fraction - so the defect is the unconditional '.000' padding, not the fraction as such. The threshold values 100.0/80.0/95.0 and the type names are from the fixture's own CreateBudget/UpdateBudget requests; the budget/farm/queue ids and the timestamps' calendar dates are per-run values filling the template.)

Cause 2 - deadline-queue-budget-lifecycle#task#8 (GetBudget after UpdateBudget, expected 200, got 200):
  $.actions[1]: expected {'type': 'STOP_SCHEDULING_AND_CANCEL_TASKS', 'thresholdPercentage': 95.0, 'description': ''}, got {'type': 'STOP_SCHEDULING_AND_CANCEL_TASKS', 'thresholdPercentage': 95.0} - the 'description' member is absent rather than ''
  $.schedule.fixed.startTime: expected '2026-12-17T00:00:00Z', got '2026-12-17T00:00:00.000Z'
  $.schedule.fixed.endTime: expected '2027-02-15T00:00:00Z', got '2027-02-15T00:00:00.000Z'

## Steps to Reproduce
Boot the emulator and replay the fixture deadline-queue-budget-lifecycle against it.

Cause 1 (task#4): CreateFarm, CreateQueue, then CreateBudget for that queue with a fixed schedule whose startTime and endTime are whole-second (midnight) instants and with two actions - 80% STOP_SCHEDULING_AND_COMPLETE_TASKS with a description, 100% STOP_SCHEDULING_AND_CANCEL_TASKS with none. Call GetBudget (GET /2023-10-12/farms/{farmId}/budgets/{budgetId}) and compare the body to the recording: schedule.fixed.startTime/endTime come back with a '.000' fraction, the actions come back in creation order instead of thresholdPercentage-descending order, and the 100% action has no 'description' member.

Cause 2 (task#8): UpdateBudget on the same budget with actionsToAdd containing a 95% STOP_SCHEDULING_AND_CANCEL_TASKS action and no description, then GetBudget again - the added action is returned without a 'description' member and the schedule timestamps again carry the '.000' fraction.
