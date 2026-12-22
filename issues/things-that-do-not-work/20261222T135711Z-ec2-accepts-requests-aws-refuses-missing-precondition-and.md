Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-security-group-ingress-protocol-cidr-and-duplicate-validation
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-security-group-ingress-protocol-cidr-and-duplicate-validation ec2-ena-queue-count-attach-and-modify-on-m6i-large ec2-sql-ha-standby-detection-credentials-arn-pattern
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AuthorizeSecurityGroupIngress|4xx->2xx|$.Response
Issue-Key: ec2|AuthorizeSecurityGroupIngress|4xx->2xx|status
Issue-Key: ec2|ModifyNetworkInterfaceAttribute|4xx->2xx|$.Response
Issue-Key: ec2|ModifyNetworkInterfaceAttribute|4xx->2xx|status
Issue-Key: ec2|EnableInstanceSqlHaStandbyDetections|4xx->2xx|$.Response
Issue-Key: ec2|EnableInstanceSqlHaStandbyDetections|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18

# EC2 accepts requests AWS refuses: missing precondition and parameter validation

> _Note: this issue was identified against the code base at commit `d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AuthorizeSecurityGroupIngress

## Description
Three EC2 operations answer HTTP 200 with a success body for requests that AWS refuses with HTTP 400. The emulator performs the mutation (or reports success for it) instead of rejecting it, so the recorded error envelope - $.Response.Errors.Error.Code, $.Response.Errors.Error.Message - is absent entirely. All three share one root cause: the operation handler runs its effect without first evaluating the request's preconditions, so no validation branch exists to emit the refusal. Each numbered cause below is a separate divergence cluster and all three must be closed before this issue is submitted.

Cause 1 of 3 - AuthorizeSecurityGroupIngress, fixture ec2-security-group-ingress-protocol-cidr-and-duplicate-validation, step task#5 (cluster also covers task#7).
AWS: recorded behavior only - the Smithy model (services/service-com-amazonaws-ec2-amazonec2) types AuthorizeSecurityGroupIngressRequest.IpProtocol as a plain String with no pattern or enum, and declares no errors for the operation (ec2Query, errors undocumented), so the recording is the requirement. AWS rejects an IP protocol token it cannot parse with HTTP 400, Code 'InvalidParameterValue', Message "Invalid value '<ipProtocol>' for IP protocol. Unknown protocol." In that message the fixed text is "Invalid value '" ... "' for IP protocol. Unknown protocol." and the only variable part is the IpProtocol value copied VERBATIM from the request - including surrounding whitespace, which is exactly what makes the recorded value unparseable. AWS does not trim the value before validating it.
Emulator: answers HTTP 200 and authorizes the rule; the whole $.Response error document is missing.
Why: a client that relies on AWS refusing a malformed protocol token believes the rule was created. Against the emulator the security group silently gains a rule AWS would never have accepted, so later assertions about the group's rule set - and any test of the client's error handling for this case - are wrong.
Fix: AuthorizeSecurityGroupIngress's input validation, ahead of the state mutation: parse IpProtocol (and each IpPermissions[].IpProtocol) strictly, without trimming, and raise InvalidParameterValue with the message above when it is not a known protocol name or number.

Cause 2 of 3 - ModifyNetworkInterfaceAttribute, fixture ec2-ena-queue-count-attach-and-modify-on-m6i-large, step task#10.
AWS: recorded behavior only - the model types the input (NetworkInterfaceId required; Attachment -> NetworkInterfaceAttachmentChanges; EnaSrdSpecification; ConnectionTrackingSpecification; Groups; SourceDestCheck; Description) and declares no errors, so the recording is the requirement. AWS refuses a modification that requires a stopped instance while the attached instance is running, with HTTP 400, Code 'IncorrectInstanceState', Message "The instance '<instanceId>' is not in the 'stopped' state." The fixed text is "The instance '" ... "' is not in the 'stopped' state."; the single variable part is the id of the instance the target network interface is attached to, taken from the emulator's own state - never a literal from one recording.
Emulator: answers HTTP 200 (empty success output - the operation's output shape is Unit) and applies the change; the $.Response error document is missing.
Why: the precondition that an ENA-queue/attachment change needs a stopped instance is a real workflow constraint. A client exercising the stop-modify-start sequence passes against the emulator without ever stopping the instance, so the emulator validates a sequence AWS rejects.
Fix: ModifyNetworkInterfaceAttribute's handler - check the attached instance's state in the emulator's instance state before mutating the interface, and raise IncorrectInstanceState with the message above when it is not 'stopped'.

Cause 3 of 3 - EnableInstanceSqlHaStandbyDetections, fixture ec2-sql-ha-standby-detection-credentials-arn-pattern, step task#5.
AWS: recorded behavior only for the error - the model declares InstanceIds (required, length 1..30) and SqlServerCredentials with pattern ^(?=.{20,2048}$)arn:aws[a-z-]*:secretsmanager:[a-z0-9-]+:\\d{12}:secret:[a-zA-Z0-9/_+=.@-]+$, and no errors. AWS refuses instances that are not SQL-license-included with HTTP 400, Code 'InvalidParameterValue', Message "Instances [<instanceIds>] are not SQL license included." The fixed text is "Instances [" ... "] are not SQL license included."; the variable part is the list of offending instance ids from the request, in request order.
Emulator: answers HTTP 200 with a success body; the $.Response error document is missing, so the request is treated as having enabled standby detection on instances that do not qualify.
Why: a client cannot distinguish an eligible instance from an ineligible one against the emulator, so license-eligibility handling is never exercised and the emulator reports a feature enabled on hosts where AWS refuses to enable it.
Fix: EnableInstanceSqlHaStandbyDetections's handler/validation - resolve each id in InstanceIds against the emulator's instance state, collect those whose platform/licence is not SQL-license-included, and raise InvalidParameterValue with the message above before recording any enablement.

Traces: ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#5 (and #task#7), ec2-ena-queue-count-attach-and-modify-on-m6i-large#task#10, ec2-sql-ha-standby-detection-credentials-arn-pattern#task#5.

## Evidence
Cause 1 - AuthorizeSecurityGroupIngress, ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#5 (affected also #task#7): status: expected 400, got 200. Replay detail, verbatim: "$.Response: missing (expected {'Errors': {'Error': {'Code': 'InvalidParameterValue', 'Message': \"Invalid value ' tcp' for IP protocol. Unknown protocol.\"}}, 'RequestID': '<shaped-not-asserted>'}, got None)". The recorded IpProtocol is a value with a leading space; the leading space is request data, not part of the message template.

Cause 2 - ModifyNetworkInterfaceAttribute, ec2-ena-queue-count-attach-and-modify-on-m6i-large#task#10: status: expected 400, got 200. Replay detail, verbatim: "$.Response: missing (expected {'Errors': {'Error': {'Code': 'IncorrectInstanceState', 'Message': \"The instance 'i-01b5ad8f8b77234aa' is not in the 'stopped' state.\"}}, 'RequestID': '<shaped-not-asserted>'}, got None)". The instance id shown is the id generated in that run and fills the template; it is not a required value.

Cause 3 - EnableInstanceSqlHaStandbyDetections, ec2-sql-ha-standby-detection-credentials-arn-pattern#task#5: status: expected 400, got 200. Replay detail, verbatim: "$.Response: missing (expected {'Errors': {'Error': {'Code': 'InvalidParameterValue', 'Message': 'Instances [i-0257d240bf6df183a] are not SQL license included.'}}, 'RequestID': '<shaped-not-asserted>'}, got None)". The instance id is per-run request data filling the template.

In all three clusters verdict is 'mismatch', expected_status 400, actual_status 200, and the diverging keys are exactly $.Response and status - the emulator emits no error document at all. RequestID is recorded as '<shaped-not-asserted>' and is not asserted.

Model grounding (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json): AuthorizeSecurityGroupIngress.IpProtocol is an unconstrained String and the operation declares no errors; ModifyNetworkInterfaceAttribute has output shape Unit and declares no errors; EnableInstanceSqlHaStandbyDetections declares InstanceIds @length(min 1, max 30), SqlServerCredentials @pattern ^(?=.{20,2048}$)arn:aws[a-z-]*:secretsmanager:[a-z0-9-]+:\\d{12}:secret:[a-zA-Z0-9/_+=.@-]+$, and no errors. Error codes, statuses and messages are therefore taken from the recordings.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: replay ec2-security-group-ingress-protocol-cidr-and-duplicate-validation and run step task#5 (AuthorizeSecurityGroupIngress with an IP protocol token carrying leading whitespace). Expect HTTP 400 with Code InvalidParameterValue and Message "Invalid value '<ipProtocol>' for IP protocol. Unknown protocol."; observe HTTP 200 and the rule authorized. Step task#7 of the same fixture reproduces it too.
3. Cause 2: replay ec2-ena-queue-count-attach-and-modify-on-m6i-large through step task#10 (ModifyNetworkInterfaceAttribute against an interface attached to a running instance). Expect HTTP 400 with Code IncorrectInstanceState and Message "The instance '<instanceId>' is not in the 'stopped' state."; observe HTTP 200 and the attribute changed.
4. Cause 3: replay ec2-sql-ha-standby-detection-credentials-arn-pattern through step task#5 (EnableInstanceSqlHaStandbyDetections naming an instance that is not SQL-license-included). Expect HTTP 400 with Code InvalidParameterValue and Message "Instances [<instanceIds>] are not SQL license included."; observe HTTP 200 with a success body.
5. Re-replay all four steps (including task#7 of the first fixture) to confirm the fix.
