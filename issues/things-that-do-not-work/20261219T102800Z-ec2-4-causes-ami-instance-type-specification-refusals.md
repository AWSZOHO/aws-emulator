Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.image-supported-instance-types-hundred-entry-limit-rejects-one-more ec2.replace-image-instance-type-specification-drops-unrestated-types-rejected ec2.run-instances-rejects-instance-types-the-ami-specification-excludes ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.run-instances-subnet-zone-mismatched-availability-zone-rejected ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.image-supported-instance-types-hundred-entry-limit-rejects-one-more|run#22|AssertionError|assert code == "InvalidParameter", f"101 entries: expected InvalidParameter, got {code!r}"
Issue-Key: ec2.replace-image-instance-type-specification-drops-unrestated-types-rejected|run#30|AssertionError|assert refused == (
Issue-Key: ec2.run-instances-rejects-instance-types-the-ami-specification-excludes|_until#18|Timeout|time.sleep(step_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ec2 — 4 causes: AMI instance-type-specification refusals use the wrong code and wording, and two launch-refusal flows never settle

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReplaceImageInstanceTypeSpecification

## Description
Four net-new root causes on the EC2 AMI instance-type-specification and cross-region launch paths. Each is grounded in a distinct failing behavioral check; a fixer must close all four before submitting.

Cause 1 of 4: ReplaceImageInstanceTypeSpecification refuses an over-length SupportedInstanceTypes list as a generic ValidationError.
AWS: Smithy — ReplaceImageInstanceTypeSpecification input InstanceTypeSpecification targets InstanceTypeSpecificationRequest; its member SupportedInstanceTypes carries @length min 0 max 100 and documents "Constraints: Maximum 100 entries." (the same holds for UnsupportedInstanceTypes). A request carrying 101 entries is refused with HTTP 400, error code InvalidParameter, and the message "The number of instance types exceeds the maximum limit. You can specify up to 100 instance types in a single request." Fixed text is the whole sentence pair; the only variable part is the limit, which is the member's modeled maximum (100) — never a value echoed from the request. The refusal leaves the previously stored 100-entry specification untouched.
Emulator: answers error code 'ValidationError' for the same request, so the check fails at `assert code == "InvalidParameter", f"101 entries: expected InvalidParameter, got {code!r}"` with "got 'ValidationError'". The message is likewise the generic Smithy constraint text, not AWS's sentence.
Why: a client that branches on InvalidParameter to trim its instance-type list sees an unmodelled ValidationError instead, so its retry/trim path never runs and the over-limit request surfaces as an unknown protocol-level fault.
Fix: the ReplaceImageInstanceTypeSpecification handler's request validation — the list-length check must raise the operation's own InvalidParameter error with AWS's wording instead of falling through to the generic shape-constraint rejecter. This is the same failure family as open issue 20261217T212524Z-ec2-answers-shape-constraint-refusals-as-generic-validationerror.md and 20261219T040114Z-ec2-refusals-answer-a-generic-validationerror-instead-of.md, but neither carries this operation or this check.
Traces: ec2.image-supported-instance-types-hundred-entry-limit-rejects-one-more

Cause 2 of 4: a launch of an instance type the AMI's instance-type specification excludes is refused with the emulator's own sentence instead of AWS's.
AWS: recorded behavior only for the message text (the model declares no errors on ReplaceImageInstanceTypeSpecification and RunInstances' refusal text is prose-only). RunInstances — including a DryRun launch — for a type that the AMI's stored InstanceTypeSpecification does not support answers HTTP 400, error code InvalidParameterCombination, message "This AMI does not support the specified instance type. Check DescribeImages for InstanceTypeSpecification, and try again." The whole sentence is fixed text: it names neither the type nor the image id.
Emulator: answers the right code but the message "The instance type 't3.micro' is not compatible with the instance type specification of image ami-0000001003702d000" — a different sentence, built from the requested instance type and the image id. (Those two values are from one run; the defect is that the template interpolates request values at all where AWS's text has none.)
Why: a client or operator matching AWS's documented sentence — or any log/alarm keyed on it — never matches, and the emulator's text invites consumers to parse an image id out of a message AWS does not put one in.
Fix: the RunInstances handler's AMI instance-type-compatibility check (its refusal construction), which must emit AWS's fixed sentence for this error class.
Traces: ec2.replace-image-instance-type-specification-drops-unrestated-types-rejected

Cause 3 of 4: the AMI instance-type-specification launch-refusal flow never settles.
AWS: RunInstances with DryRun answers immediately — DryRunOperation "Request would have succeeded, but DryRun flag is set." for a supported type and InvalidParameterCombination for an excluded one — so the whole volume → snapshot → RegisterImage → specification → three dry launches sequence completes well inside the check's budget.
Emulator: the check is killed at its 60 s budget without reaching a verdict ("Check timed out after 60.0s"), so some step of that sequence (snapshot/image reaching its terminal state, or the specification reading back) never completes.
Why: a client waiting for the AMI or its specification to become readable waits forever; nothing downstream of RegisterImage in this flow is usable.
Fix: the state transitions behind CreateSnapshot/RegisterImage and the DescribeImages projection of InstanceTypeSpecification — whichever never reaches its terminal/readable state.
Traces: ec2.run-instances-rejects-instance-types-the-ami-specification-excludes

Cause 4 of 4: the cross-region launch-refusal flow never settles.
AWS: a subnet id or security-group id minted in one Region does not resolve in another — RunInstances in us-east-1 naming a us-west-2 subnet answers InvalidSubnetID.NotFound, and with its own subnet but another Region's group answers InvalidGroup.NotFound; both are immediate refusals that launch nothing, while the same ids launch in their own Region.
Emulator: the check's process outlives its 60 s budget and is killed, so no refusal or launch verdict is reached for the two-Region flow.
Why: a client exercising region isolation cannot establish that ids are regional at all; a hung call is indistinguishable from an accepted cross-region launch.
Fix: the per-Region resource state and the RunInstances handler's subnet/security-group resolution across Regions — one of them blocks rather than resolving or refusing.
Traces: ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected

## Evidence
Cause 1 — expected: code InvalidParameter, message "The number of instance types exceeds the maximum limit. You can specify up to 100 instance types in a single request."; actual: code 'ValidationError' (AssertionError: 101 entries: expected InvalidParameter, got 'ValidationError').
Cause 2 — expected: ('InvalidParameterCombination', 'This AMI does not support the specified instance type. Check DescribeImages for InstanceTypeSpecification, and try again.'); actual: ('InvalidParameterCombination', "The instance type 't3.micro' is not compatible with the instance type specification of image ami-0000001003702d000").
Cause 3 — expected: DryRunOperation / InvalidParameterCombination answers within the budget; actual: "Check timed out after 60.0s".
Cause 4 — expected: InvalidSubnetID.NotFound then InvalidGroup.NotFound across two Regions; actual: "the check timed out: its process outlived its 60s budget and was killed".

## Steps to Reproduce
1. Create a 1 GiB gp3 volume, snapshot it, wait for 'completed', and RegisterImage over that snapshot; wait for the image to be 'available'.
2. ReplaceImageInstanceTypeSpecification with SupportedInstanceTypes of exactly 100 entries (accepted), then re-send with 101 entries and read the error code and message — observe ValidationError instead of InvalidParameter (cause 1).
3. ReplaceImageInstanceTypeSpecification with SupportedInstanceTypes=[t3.micro, t3.small] and UnsupportedInstanceTypes=[t3.nano]; re-replace with SupportedInstanceTypes=[t3.small] only; then RunInstances with DryRun=true as t3.micro and read the message (cause 2).
4. Replay ec2.run-instances-rejects-instance-types-the-ami-specification-excludes and watch it exceed 60 s without a verdict (cause 3).
5. In two Regions (us-east-1, us-west-2) create a VPC, subnet and security group each, then RunInstances in one Region naming the other Region's subnet, and again naming its own subnet with the other Region's group (cause 4).
