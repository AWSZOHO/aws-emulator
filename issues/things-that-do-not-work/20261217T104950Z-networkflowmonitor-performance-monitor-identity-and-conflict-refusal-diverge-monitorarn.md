Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: networkflowmonitor.create-performance-monitor-taken-name-rejected networkflowmonitor.performance-monitor-active-listed-then-gone-after-delete networkflowmonitor.performance-monitor-top-paths-query-runs-to-results networkflowmonitor.start-query-performance-monitor-limit-above-500-rejected
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor.create-performance-monitor-taken-name-rejected|run#19|AssertionError|assert err["Message"] == expected, f"the refusal said {err['Message']!r}"
Issue-Key: networkflowmonitor.performance-monitor-active-listed-then-gone-after-delete|run#15|AssertionError|assert re.match(arn_re, arn), f"CreatePerformanceMonitor returned monitorArn {arn!r}"
Issue-Key: networkflowmonitor.performance-monitor-top-paths-query-runs-to-results|run#18|AssertionError|assert re.fullmatch(arn_shape, monitor_arn), f"monitorArn {monitor_arn!r} does not name {name!r}"
Issue-Key: networkflowmonitor.start-query-performance-monitor-limit-above-500-rejected|run#13|AssertionError|assert re.fullmatch(arn_pattern, made["monitorArn"]), f"monitorArn {made['monitorArn']!r}"
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 7827ad91a0ab57330c68a5b6d1690f0bf613c6a5

# Performance-monitor identity and conflict refusal diverge: monitorArn uses the hyphenated 'performance-monitor' resource type, and a taken monitor name is refused with a non-AWS ConflictException message

> _Note: this issue was identified against the code base at commit `7827ad91a0ab57330c68a5b6d1690f0bf613c6a5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePerformanceMonitor

## Description
Replaying the simparity-behavioral-aws-v1 checks against the emulator leaves four networkflowmonitor checks failing, which cluster into TWO independent root causes in the performance-monitor family. Both are in CreatePerformanceMonitor's response/refusal path. There are TWO causes to close; each is numbered below and names its own failing check ids.

Cause 1 of 2: CreatePerformanceMonitor mints a monitorArn whose resource-type segment is the hyphenated 'performance-monitor' instead of AWS's single unhyphenated token 'performancemonitor'.
  AWS: Smithy (com.amazonaws.networkflowmonitor, restJson1): CreatePerformanceMonitor POST /performance-monitors, http code 201; output member monitorArn targets MonitorArn (required, @length min 20 max 512, pattern ^arn:.*$); service_info awsService.arnNamespace = "networkflowmonitor". The model constrains the ARN only to the generic ^arn:.*$ pattern and does not spell out the resource-type segment, so: recorded behavior only - every recording of this service renders a performance monitor's ARN as arn:<partition>:networkflowmonitor:<region>:<account-id>:performancemonitor/<monitorName>. The HTTP path segment 'performance-monitors' is NOT the ARN resource type; the ARN resource type carries no hyphen and is singular. Fixed text of the ARN template: 'arn:', the partition, ':networkflowmonitor:', the region, ':', the account id, ':performancemonitor/'; the only variable tail is the monitorName taken from the request.
  Emulator: returns the ARN with the resource type rendered as 'performance-monitor', e.g. arn:aws:networkflowmonitor:<region>:<account>:performance-monitor/<monitorName>. (The region, account and generated monitor name in any one replay are environment values and are not the finding; the resource-type segment is.)
  Why: the ARN is the monitor's identity on the wire. Every operation that takes a MonitorArn (GetMonitorScopeSuggestions' monitorArn query parameter, TagResource/UntagResource/ListTagsForResource' resourceArn label) is keyed on it. A client that constructs or validates the ARN in AWS's form cannot address the monitor the emulator created, and a client that stores the emulator's form and later replays it against real AWS builds ARNs AWS rejects. Checks that assert the created monitor's ARN names the monitor they asked for fail on the very first response, before any of the lifecycle under test is exercised.
  Fix: the CreatePerformanceMonitor handler's ARN construction (and whatever shared ARN builder the performance-monitor state/serializer uses to render monitorArn in GetPerformanceMonitor and ListPerformanceMonitors) - the resource-type segment must not be derived from the HTTP path segment.
  Traces: networkflowmonitor.performance-monitor-active-listed-then-gone-after-delete, networkflowmonitor.performance-monitor-top-paths-query-runs-to-results, networkflowmonitor.start-query-performance-monitor-limit-above-500-rejected.
  Note: the open wire issue 20261217T020416Z-networkflowmonitor-performance-monitor-lifecycle-responses-diverge-wrong-arn-resource.md describes the same ARN resource-type defect as its Cause 1 (from the wire corpus, fixture networkflowmonitor-performance-monitor-target-swap-lifecycle#task#5). It is recorded here because these behavioral checks are independent evidence of it and were not marked as owned; a fixer closing that issue should re-replay the three checks above as well.

Cause 2 of 2: a CreatePerformanceMonitor naming an already-taken monitor name is refused with ConflictException (correct) but with a message that is not AWS's.
  AWS: Smithy: CreatePerformanceMonitor errors include ConflictException (client error, httpError 409, documented "The requested resource is in use.") carrying a single optional `message` member; monitorName targets ResourceName (@length 1-255, pattern ^[a-zA-Z0-9_.-]+$). The model does not state the message text, so: recorded behavior only - the recorded refusal message is exactly 'A monitor with name [<monitorName>] already exists for this account'. Fixed text: 'A monitor with name [' and '] already exists for this account'; the one variable part is the monitorName copied from the request. The status (409) and error code (ConflictException) are already correct in the emulator.
  Emulator: returns 'Cannot create a performance-monitor which already exists' - a different sentence entirely, and one that does not name the monitor at all.
  Why: the error message is part of the contract for this error class. A client or operator cannot tell WHICH name collided, because the emulator's message omits the monitorName; and any client, test or runbook that matches on AWS's wording sees a non-matching string and classifies a well-understood name conflict as an unknown failure. A generic message also hides the conflict for callers that reconcile several creates in one batch.
  Fix: the ConflictException message formatter used by the CreatePerformanceMonitor handler (the name-taken branch of its validation / state insert) - emit the templated sentence with the requested monitorName substituted.
  Traces: networkflowmonitor.create-performance-monitor-taken-name-rejected.

None of the other open networkflowmonitor issues cover either cause: 20261208T030747Z-networkflowmonitor-createmonitor-validation.md is CreateMonitor region validation, 20261214T134429Z and 20261215T010056Z are listing-cursor issues, and the two 20261216T144058Z issues concern GetQueryStatus*/StopQuery* owner resolution and UpdateScope scopeId errors.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 42/46 passed (91.3%), 4 mismatched, 0 errored, 0 skipped. All 4 failures are under service heading `### networkflowmonitor`.

Cause 1 - three checks assert the created monitor's ARN names the monitor, matching rf"arn:aws[a-z-]*:networkflowmonitor:{region}:{account}:performancemonitor/{name}":
  [mismatch] networkflowmonitor.performance-monitor-active-listed-then-gone-after-delete
    AssertionError: CreatePerformanceMonitor returned monitorArn 'arn:aws:networkflowmonitor:us-west-2:000000000000:performance-monitor/sim2real-behav-nfm-perf-67473ff7181d'
  [mismatch] networkflowmonitor.performance-monitor-top-paths-query-runs-to-results
    AssertionError: monitorArn 'arn:aws:networkflowmonitor:us-west-2:000000000000:performance-monitor/sim2real-nfm-pm-c3067b1d4911' does not name 'sim2real-nfm-pm-c3067b1d4911'
  [mismatch] networkflowmonitor.start-query-performance-monitor-limit-above-500-rejected
    AssertionError: monitorArn 'arn:aws:networkflowmonitor:us-west-2:000000000000:performance-monitor/sim2real-nfm-limit-3f14fb6e6a6b'
  Expected resource-type segment: performancemonitor/<monitorName>. Actual: performance-monitor/<monitorName>. (The region us-west-2, the account 000000000000 and the generated names are environment values, not requirements.)

Cause 2 - [mismatch] networkflowmonitor.create-performance-monitor-taken-name-rejected
  The check creates a monitor, then re-creates the same monitorName with a fresh clientToken. err["Code"] == "ConflictException" passes; the message assertion fails:
    expected: f"A monitor with name [{name}] already exists for this account"
    AssertionError: the refusal said 'Cannot create a performance-monitor which already exists'

Model citations (smithy_query on services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/smithy-model/com-amazonaws-networkflowmonitor-networkflowmonitor.json): operation CreatePerformanceMonitor - POST /performance-monitors code 201, output monitorArn (MonitorArn, required, length 20-512, pattern ^arn:.*$), monitorName (ResourceName, required, pattern ^[a-zA-Z0-9_.-]+$), errors include ConflictException httpError 409; shape ConflictException - client error, httpError 409, member message (String), doc "The requested resource is in use."; shape MonitorArn - string, length 20-512, pattern ^arn:.*$.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1; all four failures are under the networkflowmonitor heading.
3. Cause 1 - replay networkflowmonitor.performance-monitor-active-listed-then-gone-after-delete (or either of the other two checks): create a VPC, POST /performance-monitors with a monitorName and one AWS::EC2::VPC target, and inspect the 201 body's monitorArn. It must match arn:aws[a-z-]*:networkflowmonitor:<region>:<account>:performancemonitor/<monitorName> - a single unhyphenated 'performancemonitor' resource type. The emulator returns '.../performance-monitor/<monitorName>'. Check the same rendering in GetPerformanceMonitor and ListPerformanceMonitors.
4. Cause 2 - replay networkflowmonitor.create-performance-monitor-taken-name-rejected: create a performance monitor named N, then call CreatePerformanceMonitor again with monitorName=N, a different target and a fresh clientToken. Expect 409 ConflictException whose message is exactly 'A monitor with name [N] already exists for this account'; the emulator answers 'Cannot create a performance-monitor which already exists'.
