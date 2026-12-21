Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-copy-snapshot-completion-duration-out-of-range-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-copy-snapshot-completion-duration-out-of-range-rejected ec2-create-volume-io1-iops-per-gib-ratio ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CopySnapshot|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CopySnapshot|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyVolume|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateVolume|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|AssociateVpcCidrBlock|4xx->2xx|$.Response
Issue-Key: ec2|AssociateVpcCidrBlock|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ec2 volume and snapshot parameter refusals: wrong error code, emulator-authored messages, and one missing refusal (5 causes)

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopySnapshot

## Description
Five net-new causes, all in EC2's request-validation layer: four refusals that AWS words one way and the emulator words another (or codes another), and one request AWS refuses that the emulator accepts. All five are ec2 wire divergences with no owning open issue in the replay report.

Cause 1 of 5 — CopySnapshot CompletionDurationMinutes above the modeled maximum.
AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2 model) CopySnapshot.CompletionDurationMinutes targets SnapshotCompletionDurationMinutesRequest with @range {min: 1, max: 2880}. The recorded AWS response refuses an over-range value with HTTP 400 and Response.Errors.Error.Code 'InvalidParameterValue'; the message is the fixed sentence "'<value>' is not a valid value for completion duration. Specify a value between 15 and 2880 minutes, in 15 minute increments only", whose only variable part is the rejected value quoted at the front (taken from the request).
Emulator: HTTP 400 but Code 'ValidationError' and the generic constraint sentence "1 validation error detected: Value '<value>' at 'completionDurationMinutes' failed to satisfy constraint: Member must have value less than or equal to 2880".
Why: a client that branches on the EC2 error code sees an error class EC2 never returns for a parameter value (EC2 query refusals for bad parameter values are InvalidParameterValue), and any message match on AWS's sentence fails.
Fix: the CopySnapshot handler's parameter validation in the ec2 service crate — the range check must raise the EC2 InvalidParameterValue error carrying AWS's completion-duration sentence rather than the generic Smithy-constraint reporter.
Traces: ec2-copy-snapshot-completion-duration-out-of-range-rejected#task#2 (also #task#3).

Cause 2 of 5 — CopySnapshot CompletionDurationMinutes that is not a 15-minute increment.
AWS: same recorded refusal class and the SAME sentence as cause 1 — "'<value>' is not a valid value for completion duration. Specify a value between 15 and 2880 minutes, in 15 minute increments only" — with the request's value quoted at the front; AWS does not word the increment failure differently from the range failure (recorded behavior).
Emulator: Code matches (InvalidParameterValue) but the message is emulator-authored: "Invalid value '<value>' for completionDurationMinutes. A completion duration is specified in 15 minute increments".
Why: the increment and range failures must be indistinguishable in wording; a client (or a test fixture) asserting AWS's sentence sees a different sentence for the same error class.
Fix: same CopySnapshot validation path — one message template for every completion-duration rejection.
Traces: ec2-copy-snapshot-completion-duration-out-of-range-rejected#task#5 (also #task#6).

Cause 3 of 5 — CreateVolume io1 IOPS-to-size ratio refusal appends a unit clause AWS does not use.
AWS: recorded behavior — HTTP 400, Code 'InvalidParameterValue', message "Iops to volume size ratio of <ratio> is too high; maximum is <max>". Fixed text: "Iops to volume size ratio of " ... " is too high; maximum is "; variable parts: the computed ratio (Iops/Size, six decimal places, from the request) and the volume type's maximum ratio rendered as a bare integer (50 for io1). The sentence ENDS at the maximum.
Emulator: same code, but the message continues: "... is too high; maximum is 50.000000 IOPS per GiB" — the maximum is rendered with six decimals and a trailing ' IOPS per GiB' unit clause.
Why: the message is a requirement; a client matching AWS's sentence (or surfacing it to a user) gets text AWS never emits.
Fix: the CreateVolume IOPS-ratio validation's message formatting in the ec2 service crate.
Traces: ec2-create-volume-io1-iops-per-gib-ratio#task#4.

Cause 4 of 5 — ModifyVolume repeats the same malformed ratio sentence.
AWS: identical requirement to cause 3 on the modify path: "Iops to volume size ratio of <ratio> is too high; maximum is <max>" (recorded behavior).
Emulator: same ' .000000 IOPS per GiB' suffix as cause 3, so the defect is duplicated in a second handler rather than shared.
Why: same as cause 3, on the resize path.
Fix: the ModifyVolume validation path; the ratio message should come from one shared formatter used by CreateVolume and ModifyVolume.
Traces: ec2-create-volume-io1-iops-per-gib-ratio#task#3.

Cause 5 of 5 — AssociateVpcCidrBlock accepts an IPv6 association with neither pool parameter.
AWS: the model makes Ipv6Pool and Ipv6IpamPoolId optional members (Smithy: AssociateVpcCidrBlock.Ipv6Pool -> Ipv6PoolEc2Id, Ipv6IpamPoolId -> IpamPoolId), so the dependency is recorded behavior only: AWS refuses the request with HTTP 400, Code 'MissingParameter', message "The request must contain either ipv6Pool or ipv6IpamPoolId" (entirely fixed text; the member names are the wire names).
Emulator: HTTP 200 with no Errors body at all — the association is performed.
Why: a client exercising the negative path is told its incomplete request succeeded, and state now holds an association AWS would never have created, so every later read of that VPC diverges too.
Fix: the AssociateVpcCidrBlock handler's pre-validation (the IPv6 branch) in the ec2 service crate — the parameter-dependency guard is absent.
Traces: ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter#task#2.

Related but NOT covering: the open issue 20261217T212524Z-ec2-accepts-ten-requests-aws-refuses-missing-validation.md lists other missing validations (CreateTags, CreateFleet, ...) and 20261218T185735Z-ec2-10-causes-refusal-messages-on-registerimage-importsnapshot.md lists other emulator-authored refusal messages; neither carries the replay keys above, which the replay report lists with an empty owned_by.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

1) ec2-copy-snapshot-completion-duration-out-of-range-rejected#task#2 (CopySnapshot), expected 400 / actual 400:
   $.Response.Errors.Error.Code: expected 'InvalidParameterValue', got 'ValidationError'
   $.Response.Errors.Error.Message: expected "'2881' is not a valid value for completion duration. Specify a value between 15 and 2880 minutes, in 15 minute increments only", got "1 validation error detected: Value '2881' at 'completionDurationMinutes' failed to satisfy constraint: Member must have value less than or equal to 2880" (cluster also covers #task#3)

2) ec2-copy-snapshot-completion-duration-out-of-range-rejected#task#5 (CopySnapshot), 400/400:
   $.Response.Errors.Error.Message: expected "'1' is not a valid value for completion duration. Specify a value between 15 and 2880 minutes, in 15 minute increments only", got "Invalid value '1' for completionDurationMinutes. A completion duration is specified in 15 minute increments" (cluster also covers #task#6)

3) ec2-create-volume-io1-iops-per-gib-ratio#task#4 (CreateVolume), 400/400:
   $.Response.Errors.Error.Message: expected 'Iops to volume size ratio of 100.000000 is too high; maximum is 50', got 'Iops to volume size ratio of 100.000000 is too high; maximum is 50.000000 IOPS per GiB'

4) ec2-create-volume-io1-iops-per-gib-ratio#task#3 (ModifyVolume), 400/400: identical message divergence

5) ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter#task#2 (AssociateVpcCidrBlock), expected 400 / actual 200:
   $.Response: missing (expected {'Errors': {'Error': {'Code': 'MissingParameter', 'Message': 'The request must contain either ipv6Pool or ipv6IpamPoolId'}}, 'RequestID': ...}, got None)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. CopySnapshot with CompletionDurationMinutes=2881 (fixture ec2-copy-snapshot-completion-duration-out-of-range-rejected, step task#2): observe Code 'ValidationError' instead of 'InvalidParameterValue'.
3. Same fixture, step task#5, CompletionDurationMinutes=1: observe the emulator's increment sentence instead of AWS's completion-duration sentence.
4. CreateVolume io1 with Iops/Size ratio 100 (fixture ec2-create-volume-io1-iops-per-gib-ratio, step task#4) and the ModifyVolume equivalent (step task#3): observe the ' .000000 IOPS per GiB' suffix.
5. AssociateVpcCidrBlock requesting an IPv6 block with neither Ipv6Pool nor Ipv6IpamPoolId (fixture ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter, step task#2): observe HTTP 200 instead of 400 MissingParameter.
