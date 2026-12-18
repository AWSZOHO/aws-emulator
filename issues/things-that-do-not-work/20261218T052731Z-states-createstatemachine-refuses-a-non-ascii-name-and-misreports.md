Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-non-ascii-name-refused-with-log-delivery
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-non-ascii-name-refused-with-log-delivery
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|CreateStateMachine|2xx->4xx|$.creationDate
Issue-Key: states|CreateStateMachine|2xx->4xx|$.stateMachineArn
Issue-Key: states|CreateStateMachine|2xx->4xx|status
Issue-Key: states|DescribeStateMachine|2xx->2xx|$.loggingConfiguration.level
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 0fd31235404bb2997627684d0ce9754d2b271596

# CreateStateMachine refuses a non-ASCII name and misreports loggingConfiguration

> _Note: this issue was identified against the code base at commit `0fd31235404bb2997627684d0ce9754d2b271596`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStateMachine

## Description
Two defects around creating a state machine with a non-ASCII name and CloudWatch log delivery. 2 causes, both on service `states`.

Cause 1 of 2 — CreateStateMachine rejects a name containing non-ASCII characters that AWS accepts (fixture stepfunctions-non-ascii-name-refused-with-log-delivery, step task#6).
AWS: Smithy: CreateStateMachine input `name` targets `Name`, a string with `@length(min 1, max 80)` and **no** `@pattern` — non-ASCII characters are not excluded by the model (contrast `TraceHeader`, which does carry `@pattern ^\p{ASCII}*$`). Recorded response: HTTP 200 with the required `stateMachineArn` and `creationDate`; the ARN's resource segment is the submitted name verbatim, including its non-ASCII characters (the recording uses a name ending in `テスト`). Variable parts: the account/region/name in the ARN and the creation timestamp.
Emulator: HTTP 400 — no `stateMachineArn`, no `creationDate`; the name is refused.
Why: a client that legitimately names workflows with non-ASCII characters (a common case for localized stacks) cannot create them on the emulator at all, and sees a refusal AWS does not produce.
Fix: CreateStateMachine's `name` validation (it must enforce only the modeled 1-80 length, not an ASCII-only character class) and the ARN construction that carries the name through.

Cause 2 of 2 — DescribeStateMachine reports a logging level the machine was not created with (fixture stepfunctions-non-ascii-name-refused-with-log-delivery, step task#8).
AWS: Smithy: `DescribeStateMachineOutput.loggingConfiguration` is a `LoggingConfiguration` whose `level` is the `LogLevel` enum, documented as "Defines which category of execution history events are logged", with `destinations` "Required, if your log level is not set to OFF". Recorded response: HTTP 200 with `loggingConfiguration.level` = `OFF` — the level AWS reports is the one that machine was actually created with (OFF being the value for a machine created without an active logging configuration), per state machine. Hypothesis: the emulator is reporting a level requested by a different create in the same fixture rather than the described machine's own stored configuration.
Emulator: HTTP 200 with `loggingConfiguration.level` = `ALL`.
Why: a client reading back a workflow's logging configuration (to assert log delivery is off, or to decide whether to attach a destination) is told logging is ALL when it is OFF, so it skips required setup or mis-audits the machine.
Fix: the CreateStateMachine/DescribeStateMachine logging-configuration state — each state machine must store and return its own loggingConfiguration, defaulting level to OFF when none was supplied.

No open issue covers these; the open `states`/sfn issues concern task dispatch and service integrations, not state-machine naming or logging configuration.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 1485 steps, 36 mismatched).

Cause 1 — CreateStateMachine, stepfunctions-non-ascii-name-refused-with-log-delivery#task#6: expected status 200, got 400; `$.stateMachineArn` missing (expected an ARN whose name segment is the submitted non-ASCII name, recorded as 'arn:aws:states:us-west-2:000000000000:stateMachine:sim2real-probe-sfn-na-d7d78117-テスト'); `$.creationDate` missing (shape asserted only).

Cause 2 — DescribeStateMachine, stepfunctions-non-ascii-name-refused-with-log-delivery#task#8: status 200 both sides; `$.loggingConfiguration.level` expected 'OFF', got 'ALL'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay stepfunctions-non-ascii-name-refused-with-log-delivery step task#6 — CreateStateMachine with a name within 1-80 characters containing non-ASCII characters; expect HTTP 200 with a stateMachineArn carrying that name, observe HTTP 400.
3. Replay step task#8 — DescribeStateMachine on the machine under test and compare loggingConfiguration.level (expect OFF, observe ALL).
