Issue-Source: trace-sweep-divergence
Issue-Trace: config-describe-remediation-exceptions-name-and-key-count-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-describe-remediation-exceptions-name-and-key-count-bounds config-describe-remediation-exceptions-rule-name-blank config-describe-remediation-execution-status-name-and-key-count-bounds config-remediation-execution-status-blank-rule-name config-rule-evaluation-status-limit-bounds list-configuration-recorders-filter-name-enum
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DescribeRemediationExceptions|4xx->4xx|$.message
Issue-Key: config|DescribeRemediationExecutionStatus|4xx->4xx|$.message
Issue-Key: config|DescribeConfigRuleEvaluationStatus|4xx->4xx|$.message
Issue-Key: config|ListConfigurationRecorders|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# ValidationException messages render collection and enum violations unlike AWS

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRemediationExceptions

## Description
This issue bundles 4 net-new causes that share one fault: the emulator produces the right HTTP status and (except where noted) the right error code, but renders the refusal MESSAGE in its own wording. AWS's message text is part of the contract, so each of these is a divergence a client asserting on refusal text will see.

Cause 1 of 4: DescribeRemediationExceptions with a ResourceKeys list past its bound.
AWS: HTTP 400 ValidationException whose message echoes the WHOLE rejected list, each element rendered as a Java-style struct: "1 validation error detected: Value '[RemediationExceptionResourceKey(resourceType=<type>, resourceId=<id>), RemediationExceptionResourceKey(resourceType=<type>, resourceId=<id>), ...]' at 'resourceKeys' failed to satisfy constraint: ...". Fixed text: the "1 validation error detected: Value '[" prefix, the per-element shape name and "(resourceType=", ", resourceId=", ")" separators, the ", " join and the "]' at 'resourceKeys' failed to satisfy constraint: " tail. Variable: the resourceType/resourceId pairs from the request and the bound from the model. Smithy: DescribeRemediationExceptions.ResourceKeys targets RemediationExceptionResourceKeys (@length 1..100); the operation models InvalidParameterValueException and InvalidNextTokenException, so the rendering is recorded behavior.
Emulator: HTTP 400 with a differently rendered message for the same request (the diverging key is $.message only; status and error code agree). The same cluster also covers a whitespace-only configRuleName step, where the emulator quotes pattern [A-Za-z0-9_-]+ instead of AWS's .*\\S.* (that pattern fault is bundled separately for other operations).
Why: a client that logs or asserts on the refusal cannot tell which keys were rejected in AWS's own terms, and SDK-level message assertions fail.
Fix: the ValidationException message builder for DescribeRemediationExceptions collection constraints.
Traces: fixture config-describe-remediation-exceptions-name-and-key-count-bounds, step task#3 (cluster also covers config-describe-remediation-exceptions-rule-name-blank#task#1).

Cause 2 of 4: DescribeRemediationExecutionStatus with a ResourceKeys list past its bound.
AWS: the same construction with the operation's own key shape: "1 validation error detected: Value '[ResourceKey(resourceType=<type>, resourceId=<id>), ...]' at 'resourceKeys' failed to satisfy constraint: ..." — note the element is rendered as ResourceKey(...), not RemediationExceptionResourceKey(...). Smithy: DescribeRemediationExecutionStatus.ResourceKeys targets ResourceKeys (@length 1..100).
Emulator: a different rendering of $.message for the same request.
Why: as Cause 1; additionally the element shape name differs per operation, so a single generic renderer cannot be correct for both.
Fix: the ValidationException message builder for DescribeRemediationExecutionStatus collection constraints.
Traces: fixture config-describe-remediation-execution-status-name-and-key-count-bounds, step task#3 (cluster also covers config-remediation-execution-status-blank-rule-name#task#1).

Cause 3 of 4: DescribeConfigRuleEvaluationStatus naming a rule that does not exist.
AWS: HTTP 400 NoSuchConfigRuleException with the PLURAL, value-free message "One or more ConfigRules provided in the request are invalid. Please check the configRule names." — this message is entirely fixed text and names no rule, because the input takes a LIST of names. Smithy: DescribeConfigRuleEvaluationStatus.ConfigRuleNames targets ConfigRuleNames (@length 0..25) and the operation models NoSuchConfigRuleException (httpError 400).
Emulator: same status and error code, but the singular, value-interpolated form "The ConfigRule '<configRuleName>' provided in the request is invalid. Please check the configRule name."
Why: the emulator leaks a specific rule name into a message AWS deliberately keeps generic for list inputs, so message assertions fail and clients may wrongly infer that only the named rule was at fault.
Fix: the NoSuchConfigRuleException message selected by the DescribeConfigRuleEvaluationStatus handler — use the list-input (plural) text.
Traces: fixture config-rule-evaluation-status-limit-bounds, step task#2.

Cause 4 of 4: ListConfigurationRecorders with a Filters[].filterName outside the enum.
AWS: HTTP 400 ValidationException whose message OMITS the offending value: "1 validation error detected: Value at 'filters.1.member.filterName' failed to satisfy constraint: Member must satisfy enum value set: [recordingScope]". Fixed text is the whole message apart from the member path index and the enum value list; notably there is no "'<value>'" between "Value" and "at". Smithy: ConfigurationRecorderFilter.filterName targets ConfigurationRecorderFilterName, whose only value is recordingScope; ListConfigurationRecorders models ValidationException (httpError 400).
Emulator: inserts the rejected value — "1 validation error detected: Value 'RecordingScope' at 'filters.1.member.filterName' failed to satisfy constraint: Member must satisfy enum value set: [recordingScope]".
Why: the emulator's message differs from AWS's for every enum violation on this member, so clients asserting the refusal text diverge; the inserted value is also the kind of echo AWS suppresses here.
Fix: the enum-violation branch of the ListConfigurationRecorders ValidationException message builder.
Traces: fixture list-configuration-recorders-filter-name-enum, step task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (171 fixtures, 774 steps, 64 mismatched). All four clusters diverge on $.message only; status 400 in each case matches.

Cause 1 — config-describe-remediation-exceptions-name-and-key-count-bounds#task#3, DescribeRemediationExceptions, expected 400 / actual 400:
  $.message expected "1 validation error detected: Value '[RemediationExceptionResourceKey(resourceType=AWS::S3::Bucket, resourceId=<id-001>), RemediationExceptionResourceKey(resourceType=AWS::S3::Bucket, resourceId=<id-002>), ...]' at 'resourceKeys' failed to satisfy constraint: ..."; the emulator's text differs. Cluster also covers config-describe-remediation-exceptions-rule-name-blank#task#1.

Cause 2 — config-describe-remediation-execution-status-name-and-key-count-bounds#task#3, DescribeRemediationExecutionStatus:
  $.message expected "1 validation error detected: Value '[ResourceKey(resourceType=AWS::S3::Bucket, resourceId=<id-000>), ResourceKey(resourceType=AWS::S3::Bucket, resourceId=<id-001>), ...]' at 'resourceKeys' failed to satisfy constraint: ..."; the emulator's text differs. Cluster also covers config-remediation-execution-status-blank-rule-name#task#1.

Cause 3 — config-rule-evaluation-status-limit-bounds#task#2, DescribeConfigRuleEvaluationStatus:
  $.message: expected 'One or more ConfigRules provided in the request are invalid. Please check the configRule names.', got "The ConfigRule '<ruleName>' provided in the request is invalid. Please check the configRule name."

Cause 4 — list-configuration-recorders-filter-name-enum#task#2, ListConfigurationRecorders:
  $.message: expected "1 validation error detected: Value at 'filters.1.member.filterName' failed to satisfy constraint: Member must satisfy enum value set: [recordingScope]", got "1 validation error detected: Value 'RecordingScope' at 'filters.1.member.filterName' failed to satisfy constraint: Member must satisfy enum value set: [recordingScope]"

Model evidence: RemediationExceptionResourceKeys and ResourceKeys are both @length 1..100 lists; ConfigRuleNames is @length 0..25; ConfigurationRecorderFilterName enum values = [recordingScope]; DescribeConfigRuleEvaluationStatus models NoSuchConfigRuleException (400) and ListConfigurationRecorders models ValidationException (400).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: config-describe-remediation-exceptions-name-and-key-count-bounds#task#3 — DescribeRemediationExceptions with a ResourceKeys list past its bound; compare the ValidationException message rendering of the rejected list.
4. Cause 2: config-describe-remediation-execution-status-name-and-key-count-bounds#task#3 — the same for DescribeRemediationExecutionStatus (elements render as ResourceKey(...)).
5. Cause 3: config-rule-evaluation-status-limit-bounds#task#2 — DescribeConfigRuleEvaluationStatus naming an absent rule; expect the plural, value-free message.
6. Cause 4: list-configuration-recorders-filter-name-enum#task#2 — ListConfigurationRecorders with Filters[0].filterName set to a non-enum value; expect a message with no value echoed between 'Value' and 'at'.
