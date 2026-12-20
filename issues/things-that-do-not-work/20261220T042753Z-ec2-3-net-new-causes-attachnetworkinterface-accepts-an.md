Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ena-queue-count-above-the-per-interface-maximum-rejected-on-attach ec2.launch-template-client-token-reused-with-other-data-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.run-instances-subnet-zone-mismatched-availability-zone-rejected ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.ena-queue-count-above-the-per-interface-maximum-rejected-on-attach|_refusal#22|AssertionError|raise AssertionError(f"the request should have been refused but succeeded: {result!r}")
Issue-Key: ec2.launch-template-client-token-reused-with-other-data-rejected|run#11|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 97dbb9bd680219eadd80c588fe257142a9942a98

# ec2 — 3 net-new causes: AttachNetworkInterface accepts an EnaQueueCount over the per-interface maximum, the reused-ClientToken CreateLaunchTemplate message drops AWS's trailing period, and the m8i-flex.2xlarge ENA-queue flow never settles

> _Note: this issue was identified against the code base at commit `97dbb9bd680219eadd80c588fe257142a9942a98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachNetworkInterface

## Description
THREE net-new root causes in the ec2 emulator crate (services/service-com-amazonaws-ec2-amazonec2). All three failing checks are listed under '### ec2' in the suite report and none of them is marked 'ALREADY FILED' or 'OWNED by', so none carries an owning issue's replay key. A fixer must close all three before submitting.

=== Cause 1 of 3: AttachNetworkInterface accepts an EnaQueueCount above the instance type's per-interface maximum ===
Failing check: ec2.ena-queue-count-above-the-per-interface-maximum-rejected-on-attach.
AWS:      Smithy (com.amazonaws.ec2#AmazonEC2): AttachNetworkInterfaceRequest.EnaQueueCount is an Integer member; the ceiling it must respect is published by DescribeInstanceTypes as NetworkInfo.NetworkCards[].MaximumEnaQueueCountPerInterface. The EC2 model declares no operation errors (ec2Query refusals are recorded behavior). Reference https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/ena-queues.html. Recorded behavior: an attach whose EnaQueueCount exceeds that published per-interface maximum is refused HTTP 400 with error code InvalidParameterValue and the message "The ENA queue count for an interface on network card <networkCardIndex> exceeds the maximum allowed value of <maximum>" — the sentence is fixed text apart from <networkCardIndex> (the NetworkCardIndex of the card the interface lands on) and <maximum> (that card's published MaximumEnaQueueCountPerInterface). Nothing is attached: the interface stays Status 'available' with no Attachment member, and the instance still lists only its primary interface. The identical attach AT the maximum is accepted and the instance's Attachment reads that EnaQueueCount back on DeviceIndex 1.
Emulator: the over-maximum attach is ACCEPTED — HTTP 200 with {'AttachmentId': 'eni-attach-...', 'NetworkCardIndex': 0} — instead of being refused. Replayed on the smallest type with a configurable one-queue ceiling (DescribeInstanceTypes reported MaximumEnaQueueCountPerInterface correctly for it, so the ceiling IS readable; only the enforcement is missing), attaching with twice that ceiling succeeds and creates an attachment real AWS would never create.
Why:      a client that sizes queues from DescribeInstanceTypes and relies on EC2 to refuse an over-sized request gets an attachment that cannot exist on AWS, never sees InvalidParameterValue or its message, and leaves the interface in a state (attached with an impossible queue count) no AWS account can reach. Error-handling and capacity-planning paths are never exercised.
Fix:      the AttachNetworkInterface handler's EnaQueueCount validation in the ec2 crate — compare the requested count against the target network card's MaximumEnaQueueCountPerInterface before mutating any interface/attachment state, and emit InvalidParameterValue with AWS's sentence above. Open issue 20261217T212524Z-ec2-attachnetworkinterface-never-validates-enaqueuecount-and-describeinstancetypes-omits.md describes this same over-permissive attach as its Cause 1 but does NOT carry this check's replay key (the check is absent from its Issue-Trace-Ids), and it states only that AWS answers 'a 4xx client error' — it does not state the error code and message this check asserts. Open issue 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md owns the sibling type-by-type ENA checks but likewise not this one.

=== Cause 2 of 3: CreateLaunchTemplate's IdempotentParameterMismatch message is missing AWS's trailing period ===
Failing check: ec2.launch-template-client-token-reused-with-other-data-rejected.
AWS:      Smithy: CreateLaunchTemplateRequest.ClientToken carries @idempotencyToken; the model declares no operation errors, so the refusal is recorded behavior. Replaying a ClientToken already used for CreateLaunchTemplate with DIFFERENT LaunchTemplateData is refused HTTP 400 with error code IdempotentParameterMismatch and the message "Client token already used before." — entirely fixed text, with no request values and a terminating period. The refusal leaves the first template untouched (it still holds exactly version 1 with its original LaunchTemplateData) and mints no second template; the same changed data under a FRESH token is accepted as its own template.
Emulator: the code is right but the message is "Client token already used before" — AWS's sentence with its trailing period dropped. Observed as ('IdempotentParameterMismatch', 'Client token already used before').
Why:      the message is part of the error contract. Any client, SDK retry wrapper, log scraper or test that matches AWS's documented sentence exactly fails against the emulator even though the status and code are right, and the divergence is invisible to code that only inspects the code.
Fix:      the CreateLaunchTemplate handler's client-token/idempotency branch in the ec2 crate — emit AWS's sentence verbatim, including the terminating period. Only the message text is wrong here; the status, the code, and the no-second-template/no-second-version behaviour the check also asserts were not reached because the message assertion fired first, so re-replay the check to confirm them.

=== Cause 3 of 3: the m8i-flex.2xlarge per-interface ENA-queue flow never completes inside a client's session ===
Failing check: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.
AWS:      recorded behavior only, with the published limit as its reference (https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/ena-queues.html). DescribeInstanceTypes for this type publishes NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface; RunInstances with NetworkInterfaces[0].EnaQueueCount above that maximum is refused with InvalidParameterValue and "The ENA queue count for an interface on network card <networkCardIndex> exceeds the maximum allowed value of <maximum>" (fixed text apart from the card index and the type's published maximum) and starts no instance, while the same launch at the maximum is accepted and DescribeInstances reads the EnaQueueCount back on the primary interface's Attachment. Every stage of that flow settles promptly enough for one client session.
Emulator: nothing is graded at all — the replay reports "Error: the check timed out: its process outlived its 60s budget and was killed". Hypothesis: a call this flow polls (the launch reaching running, or the describe the ceiling is read from) does not settle inside the budget, so neither the refusal nor the at-the-limit launch and read-back is ever issued.
Why:      the whole flexible-ENA-queue contract for this instance type is unverifiable: a client cannot learn the published maximum, cannot rely on the over-maximum launch being refused, and cannot read the applied queue count back off the attachment. A client polling this flow consumes its whole session with no verdict.
Fix:      the ec2 crate's RunInstances ENA-queue validation, the DescribeInstanceTypes network-card catalog entry it reads the maximum from, and whatever in the launch/terminate path does not settle promptly. Open issue 20261220T002419Z-ec2-3-net-new-causes-createfleet-s-launch.md already describes this same timeout as its Cause 3 and lists this check in its Issue-Trace-Ids, but the suite report does not mark the check OWNED (that issue carries no replay key for it), so it is re-filed here rather than dropped; a fixer closing that issue's Cause 3 closes this one too.

Traces:   ec2.ena-queue-count-above-the-per-interface-maximum-rejected-on-attach, ec2.launch-template-client-token-reused-with-other-data-rejected, ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 2235/3271 passed (68.3%); service ec2 1425/2004 with 579 failures, of which these three are among the only four in the whole report that are marked neither 'ALREADY FILED' nor 'OWNED by'.

Cause 1 — [mismatch] ec2.ena-queue-count-above-the-per-interface-maximum-rejected-on-attach
  File "check_ec2_ena_queue_count_above_the_per_interface_maximum_rejected_on_attach.py", line 188, in run
    got = _refusal(lambda: ec2.attach_network_interface(
  File "...", line 43, in _refusal
    raise AssertionError(f"the request should have been refused but succeeded: {result!r}")
  AssertionError: the request should have been refused but succeeded: {'AttachmentId': 'eni-attach-...', 'NetworkCardIndex': 0, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected (AWS): HTTP 400, code InvalidParameterValue, message "The ENA queue count for an interface on network card <networkCardIndex> exceeds the maximum allowed value of <maximum>" — fixed text apart from the card index and that card's published MaximumEnaQueueCountPerInterface; the interface stays Status 'available' with no Attachment, and the instance still lists only its primary interface.
  Actual (emulator): HTTP 200 with an AttachmentId and NetworkCardIndex, i.e. the attach was made.
  Already correct in the emulator (do not regress): DescribeInstanceTypes publishes MaximumEnaQueueCountPerInterface for this type (the check asserts it before the attach and that assertion passed), and the launch at the maximum with EnaQueueCount on the primary interface is accepted and read back.

Cause 2 — [mismatch] ec2.launch-template-client-token-reused-with-other-data-rejected
  File "check_ec2_launch_template_client_token_reused_with_other_data_rejected.py", line 101, in run
    assert got == (...)
  AssertionError: the reused token with other data answered ('IdempotentParameterMismatch', 'Client token already used before')
  Expected (AWS): ('IdempotentParameterMismatch', 'Client token already used before.') — note the terminating period; entirely fixed text.
  Actual (emulator): ('IdempotentParameterMismatch', 'Client token already used before') — the same sentence without its period.

Cause 3 — [mismatch] ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  Nothing graded. Expected (AWS): DescribeInstanceTypes publishes NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface for the type; RunInstances with an EnaQueueCount above it is refused with InvalidParameterValue and the sentence above and starts no instance; the same launch at the maximum is accepted and the primary Attachment reads that EnaQueueCount back.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 ec2 clients at it.

Cause 1 (AttachNetworkInterface EnaQueueCount): pick the instance type whose DescribeInstanceTypes NetworkCards[0].MaximumEnaQueueCountPerInterface is 1 (the smallest type with configurable queues — the check uses m8azn.medium). Create a VPC and a subnet in a zone that offers it, CreateNetworkInterface in that subnet, and RunInstances that type with NetworkInterfaces=[{'DeviceIndex':0,'SubnetId':<subnet>,'EnaQueueCount':1}]. Wait for it to be running, then call ec2.attach_network_interface(NetworkInterfaceId=<eni>, InstanceId=<iid>, DeviceIndex=1, EnaQueueCount=2). Expect HTTP 400 InvalidParameterValue with "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 1", the interface still Status 'available' with no Attachment, and the instance still listing only its primary interface; the emulator answers 200 with an AttachmentId. Then repeat with EnaQueueCount=1 to confirm the at-the-maximum attach still succeeds and reads back on DeviceIndex 1.

Cause 2 (CreateLaunchTemplate token reuse): ec2.create_launch_template(LaunchTemplateName=<name>, ClientToken=<token>, LaunchTemplateData={'InstanceType':'t3.micro'}), then call it again with the SAME name and token but LaunchTemplateData={'InstanceType':'t3.small'}. Expect IdempotentParameterMismatch with the message "Client token already used before." (with the period); the emulator omits the period. Then confirm the template still holds exactly version 1 with t3.micro, that no second template appeared, and that the changed data under a fresh token is accepted as its own template.

Cause 3 (m8i-flex.2xlarge ENA queues): ec2.describe_instance_types(InstanceTypes=['m8i-flex.2xlarge']) and read NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface; then run_instances with NetworkInterfaces=[{'DeviceIndex':0,'SubnetId':<subnet>,'EnaQueueCount': <maximum*2>}] expecting InvalidParameterValue, then the identical call at the maximum expecting success and an Attachment reading that EnaQueueCount. Time each call: against the emulator the 60 s session is gone before anything is graded.

Re-replay ec2.ena-queue-count-above-the-per-interface-maximum-rejected-on-attach, ec2.launch-template-client-token-reused-with-other-data-rejected and ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected to confirm the fix.
