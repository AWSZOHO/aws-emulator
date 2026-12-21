Issue-Source: trace-sweep-divergence
Issue-Trace: emr-describe-step-cluster-id-length-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-describe-step-cluster-id-length-edge emr-get-session-id-length-bound emr-get-session-id-length-edge emr-list-steps-cluster-id-length-edge emr-on-cluster-app-ui-url-id-length-edge emr-terminate-session-id-length-edge list-bootstrap-actions-cluster-id-past-max-length list-instance-groups-cluster-id-past-max-length
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|DescribeStep|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|GetSession|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|ListSteps|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|TerminateSession|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|ListBootstrapActions|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|ListBootstrapActions|4xx->4xx|$.message
Issue-Key: elasticmapreduce|ListInstanceGroups|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|ListInstanceGroups|4xx->4xx|$.message
Issue-Related: 20261217T001156Z-elasticmapreduce-emr-length-and-control-character-identifier-refusals-emit.md
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 0f2ab5ef8f2dbdad7d1044c17c171e0754898b69

# EMR cluster-id refusals reword AWS's message, change the exception type and lower-case the echoed id

> _Note: this issue was identified against the code base at commit `0f2ab5ef8f2dbdad7d1044c17c171e0754898b69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStep

## Description
This issue bundles 9 net-new root causes in the EMR crate (service token `elasticmapreduce`) that share ONE fault on the validation plane of the read/list/session operations: when an over-long cluster id reaches them, the emulator answers `InvalidRequestException` with a RE-WORDED sentence -- `Cluster id '<value>' is not valid.` (space-separated English member name, capital C) -- where real EMR answers `ValidationException` with `<memberName> '<value>' is not valid.` using the input member's wire name in lower camel case (`clusterId`, or the composite `sessionId` on the session operations). On two of the operations the emulator additionally LOWER-CASES the echoed identifier, so the value in the message is not the value the request sent.

The requirement's fixed text is the member name + ` '` + the rejected value + `' is not valid.`, and the requirement's variable parts are the input member name and the value from the request. The concrete probe ids in the recordings (`j-QQQ...`, `j-EDGEEDGE...`) are per-run inputs and are not part of the template. `__type` must be `ValidationException` wherever the recording shows it.

Note: open issue 20261209T115042Z-elasticmapreduce-emr-identifier-refusals-answer-a-generic-framework-validationexception.md covers related wording faults on AddTags / DescribePersistentAppUI / ListInstances / PutAutoScalingPolicy, and open issue 20261119T140639Z-elasticmapreduce-emr-400-refusal-messages-name-the-wrong-member.md covers CreateStudio. Neither carries a replay key for any of the nine steps below, so neither covers them.

Cause 1 of 9: DescribeStep's over-long-cluster-id refusal renames the member and uses InvalidRequestException.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) DescribeStep(ClusterId required target ClusterId @length 0..256, StepId required) -> InvalidRequestException (400), InternalServerException (500). Recorded behavior: HTTP 400 with `__type` = `ValidationException` and `message` = `clusterId '<value>' is not valid.`
Emulator: HTTP 400 with `__type` = `InvalidRequestException` and `message` = `Cluster id '<value>' is not valid.`
Why: a generated SDK dispatches on `__type`, so the refusal lands in the wrong error branch; a client matching the message text never matches `clusterId '...'`.
Fix: DescribeStep's refusal branch and the EMR validation-message renderer -- raise `ValidationException` and name the input member.
Traces: emr-describe-step-cluster-id-length-edge#task#2 (cluster also covers task#4).

Cause 2 of 9: GetSession's over-long-session-id refusal renames the member, drops the composite id and uses InvalidRequestException.
AWS: Smithy: GetSession(ClusterId required @length 0..256, SessionId required @length 0..256) -> InvalidRequestException (400). Recorded behavior: HTTP 400 with `__type` = `ValidationException` and `message` = `sessionId '<clusterId>/session/<sessionId>' is not valid.` -- EMR reports the pair as one composite session identifier.
Emulator: HTTP 400 with `__type` = `InvalidRequestException` and `message` = `Cluster id '<clusterId>' is not valid.` -- the composite identifier never appears and the fault is attributed to ClusterId.
Why: the caller is pointed at the wrong input member and loses the session identifier it would log or retry against.
Fix: GetSession's refusal branch in the EMR crate -- compose the session identifier and raise `ValidationException`.
Traces: emr-get-session-id-length-bound#task#2 (cluster also covers emr-get-session-id-length-edge#task#1, #task#3, #task#4).

Cause 3 of 9: ListSteps' over-long-cluster-id refusal renames the member and uses InvalidRequestException.
AWS: Smithy: ListSteps(ClusterId required target ClusterId @length 0..256) -> InvalidRequestException (400). Recorded: `__type` = `ValidationException`, `message` = `clusterId '<value>' is not valid.`
Emulator: `__type` = `InvalidRequestException`, `message` = `Cluster id '<value>' is not valid.`
Fix: ListSteps' refusal branch and message renderer.
Traces: emr-list-steps-cluster-id-length-edge#task#2 (cluster also covers task#4).

Cause 4 of 9: GetOnClusterAppUIPresignedURL's over-long-cluster-id refusal renames the member.
AWS: Smithy: GetOnClusterAppUIPresignedURL(ClusterId required target XmlStringMaxLen256 @length 0..256) -> InvalidRequestException (400). Recorded: `message` = `clusterId '<value>' is not valid.`
Emulator: `message` = `Cluster id '<value>' is not valid.`
Fix: GetOnClusterAppUIPresignedURL's message renderer.
Traces: emr-on-cluster-app-ui-url-id-length-edge#task#2 (cluster also covers task#3).

Cause 5 of 9: TerminateSession's over-long-session-id refusal renames the member, drops the composite id and uses InvalidRequestException.
AWS: Smithy: TerminateSession(ClusterId required @length 0..256, SessionId required @length 0..256) -> InvalidRequestException (400). Recorded: `__type` = `ValidationException`, `message` = `sessionId '<clusterId>/session/<sessionId>' is not valid.`
Emulator: `__type` = `InvalidRequestException`, `message` = `Cluster id '<clusterId>' is not valid.`
Fix: TerminateSession's refusal branch in the EMR crate.
Traces: emr-terminate-session-id-length-edge#task#1 (cluster also covers task#3).

Cause 6 of 9: ListBootstrapActions' over-long-cluster-id refusal renames the member, uses InvalidRequestException AND lower-cases the echoed id.
AWS: Smithy: ListBootstrapActions(ClusterId required target ClusterId @length 0..256, Marker) -> InvalidRequestException (400). Recorded: `__type` = `ValidationException`, `message` = `clusterId '<value>' is not valid.` with the value echoed in the case the request sent it.
Emulator: `__type` = `InvalidRequestException`, `message` = `Cluster id '<value lower-cased>' is not valid.`
Why: on top of the type and wording divergence, case-folding the echoed id means the payload does not contain the id the client sent, so the client cannot correlate the refusal with its request.
Fix: ListBootstrapActions' refusal branch and the EMR message renderer -- echo the request bytes verbatim, no case folding.
Traces: list-bootstrap-actions-cluster-id-past-max-length#task#2.

Cause 7 of 9: ListInstanceGroups' over-long-cluster-id refusal renames the member, uses InvalidRequestException AND lower-cases the echoed id.
AWS: Smithy: ListInstanceGroups(ClusterId required target ClusterId @length 0..256, Marker) -> InvalidRequestException (400). Recorded: `__type` = `ValidationException`, `message` = `clusterId '<value>' is not valid.`
Emulator: `__type` = `InvalidRequestException`, `message` = `Cluster id '<value lower-cased>' is not valid.`
Fix: ListInstanceGroups' refusal branch and the EMR message renderer.
Traces: list-instance-groups-cluster-id-past-max-length#task#2.

Cause 8 of 9: ListBootstrapActions' length refusal on the request-validation path emits the framework sentence and lower-cases the echoed id.
AWS: as cause 6. Recorded: HTTP 400, `message` = `clusterId '<value>' is not valid.`
Emulator: HTTP 400, `message` = `1 validation error detected: Value '<value lower-cased, truncated>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256` -- generic framework wording, a `... [N bytes]` marker AWS never emits, and a case-folded value.
Fix: ListBootstrapActions' identifier validation / message renderer in the EMR crate.
Traces: list-bootstrap-actions-cluster-id-past-max-length#task#1.

Cause 9 of 9: ListInstanceGroups' length refusal on the request-validation path emits the framework sentence and lower-cases the echoed id.
AWS: as cause 7. Recorded: HTTP 400, `message` = `clusterId '<value>' is not valid.`
Emulator: HTTP 400, `message` = `1 validation error detected: Value '<value lower-cased, truncated>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256`.
Fix: ListInstanceGroups' identifier validation / message renderer in the EMR crate.
Traces: list-instance-groups-cluster-id-past-max-length#task#1.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: steps_total 856, steps_passed 772, steps_mismatched 82, score_pct 90.2, emulator_up true, bootstrap_signal false, divergence_count 54). All 9 clusters below are net-new: empty `stub_path`, empty `owned_by`.

1. emr-describe-step-cluster-id-length-edge#task#2 DescribeStep, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "clusterId 'j-QQQ...Q' is not valid.", got "Cluster id 'j-QQQ...Q' is not valid.")`; divergence_key service=elasticmapreduce|DescribeStep|status=400->400|keys=$.__type,$.message; affected_count 2.
2. emr-get-session-id-length-bound#task#2 GetSession, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "sessionId 'j-SIM2REALUNKN0/session/s-SIM2REALZZZ...Z' is not valid.", got "Cluster id 'j-SIM2REALUNKN0' is not valid.")`; affected_count 4.
3. emr-list-steps-cluster-id-length-edge#task#2 ListSteps, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "clusterId 'j-QQQ...Q' is not valid.", got "Cluster id 'j-QQQ...Q' is not valid.")`; affected_count 2.
4. emr-on-cluster-app-ui-url-id-length-edge#task#2 GetOnClusterAppUIPresignedURL, 400->400: `$.message: value_mismatch (expected "clusterId 'j-WWW...W' is not valid.", got "Cluster id 'j-WWW...W' is not valid.")`; affected_count 2.
5. emr-terminate-session-id-length-edge#task#1 TerminateSession, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "sessionId 'j-CCC...C/session/is-7k2m9p4q1r8s3' is not valid.", got "Cluster id 'j-CCC...C' is not valid.")`; affected_count 2.
6. list-bootstrap-actions-cluster-id-past-max-length#task#2 ListBootstrapActions, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "clusterId 'j-EDGEEDGE...ID' is not valid.", got "Cluster id 'j-edgeedge...id' is not valid.")` -- note the expected value is upper-case and the actual is lower-case; the case folding is the emulator's.
7. list-instance-groups-cluster-id-past-max-length#task#2 ListInstanceGroups, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "clusterId 'j-EDGEEDGE...ID' is not valid.", got "Cluster id 'j-edgeedge...id' is not valid.")`.
8. list-bootstrap-actions-cluster-id-past-max-length#task#1 ListBootstrapActions, 400->400: `$.message: value_mismatch (expected "clusterId 'j-EDGEEDGE...IDS' is not valid.", got "1 validation error detected: Value 'j-edgeedge...id... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256")`.
9. list-instance-groups-cluster-id-past-max-length#task#1 ListInstanceGroups, 400->400: `$.message: value_mismatch (expected "clusterId 'j-EDGEEDGE...IDS' is not valid.", got "1 validation error detected: Value 'j-edgeedge...id... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256")`.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`). All nine must pass before this issue is closed:
1. emr-describe-step-cluster-id-length-edge#task#2 -- DescribeStep with a ClusterId past the 256-char bound; assert 400, `__type` `ValidationException`, `message` == `clusterId '<id>' is not valid.`
2. emr-get-session-id-length-bound#task#2 -- GetSession with an over-long SessionId; assert 400, `__type` `ValidationException`, `message` == `sessionId '<clusterId>/session/<sessionId>' is not valid.`
3. emr-list-steps-cluster-id-length-edge#task#2 -- ListSteps, same assertions as step 1.
4. emr-on-cluster-app-ui-url-id-length-edge#task#2 -- GetOnClusterAppUIPresignedURL with an over-long ClusterId; assert `message` == `clusterId '<id>' is not valid.`, not `Cluster id '<id>' is not valid.`
5. emr-terminate-session-id-length-edge#task#1 -- TerminateSession with an over-long SessionId; assert `__type` `ValidationException` and the composite `sessionId '<clusterId>/session/<sessionId>' is not valid.` sentence.
6. list-bootstrap-actions-cluster-id-past-max-length#task#2 -- ListBootstrapActions with a ClusterId past the bound; assert `__type` `ValidationException`, `message` == `clusterId '<id>' is not valid.` and that the echoed id has the SAME case as the one sent.
7. list-instance-groups-cluster-id-past-max-length#task#2 -- ListInstanceGroups, same assertions as step 6.
8. list-bootstrap-actions-cluster-id-past-max-length#task#1 -- ListBootstrapActions with a 257-char ClusterId; assert `message` == `clusterId '<id>' is not valid.`, with the full un-truncated id in its original case and no `... [N bytes]` marker.
9. list-instance-groups-cluster-id-past-max-length#task#1 -- ListInstanceGroups, same assertions as step 8.
