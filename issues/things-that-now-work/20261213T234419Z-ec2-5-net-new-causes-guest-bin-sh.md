Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point|run#27|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7e70298902675e2a2503670c8c3e549f713027c5

# ec2: AttachVolume's refusal of a non-EBS device name was re-worded as an in-use attachment point

> _Note: this report was filed as a bundle of five causes against the code base at commit
> `7e70298902675e2a2503670c8c3e549f713027c5`. Only the `AttachVolume` cause (cause 2 of the five) is
> resolved, and only its trace id and replay key are carried here. The four GUEST-OBSERVABLE causes —
> an arm64 guest's own `/bin/sh` not being an `EM_AARCH64` ELF object, a guest userland with no
> filesystem tooling, and the two instance-data-plane scenarios that never reach a verdict — were
> re-filed on their own as
> `issues/things-that-do-not-work/20261214T000000Z-ec2-4-guest-observable-causes-no-userland.md`,
> which carries their trace ids and replay keys, so none of them is reported as working here._

## Operation
AttachVolume

## Description
AttachVolume at a non-EBS device name is refused with the wrong message (and the wrong error class).
AWS: Smithy: AttachVolume input members Device (String, required), InstanceId, VolumeId; the ec2Query
protocol models no errors on the operation, so the status/code/message are recorded behavior only.
The recording shows HTTP 400 with Code `InvalidParameterValue` and message `Value (/dev/nvme1n1) for
parameter device is invalid. /dev/nvme1n1 is not a valid EBS device name.` — an NVMe instance-store
guest path is not an EBS attachment point
(https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/device_naming.html). Fixed text of that message:
`Value (` + `) for parameter device is invalid. ` + ` is not a valid EBS device name.`; the variable
parts are the request's Device value, substituted twice.
Emulator: the error code was right but the message was `Invalid value '/dev/nvme1n1' for unixDevice.
Attachment point /dev/nvme1n1 is already in use` — the wording of a *different* refusal class
(attachment point already occupied), re-using the `unixDevice` parameter name and claiming an
occupancy conflict that does not exist.
Why: a client that parses or logs the refusal cannot distinguish "this device name is not a valid EBS
attachment point" from "that attachment point is taken". The first is a permanent request defect
(pick a /dev/xvd* name), the second is retryable after a detach — so a client built on AWS's message
retries forever or mis-reports the cause to its operator.
Fix: the AttachVolume handler's Device validation — classify a device name outside the EBS
device-naming space as an invalid-parameter-value on `device` and emit AWS's wording, before the
attachment-point occupancy check runs.
Traces: ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point.

## Evidence
AttachVolume(VolumeId=<gp3 volume>, InstanceId=<t3/nitro instance>, Device=/dev/nvme1n1).
  Expected: HTTP 400, Code InvalidParameterValue, Message `Value (/dev/nvme1n1) for parameter device
  is invalid. /dev/nvme1n1 is not a valid EBS device name.`
  Actual:   Code InvalidParameterValue, Message `Invalid value '/dev/nvme1n1' for unixDevice.
  Attachment point /dev/nvme1n1 is already in use`
  (fixed text is `Value (...) for parameter device is invalid. ... is not a valid EBS device name.`;
  the only variable part is the request's Device value, which appears twice.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Create a gp3 volume in the instance's AZ, then call AttachVolume with Device='/dev/nvme1n1' (the
   guest path of the instance-store namespace) and compare Error.Code and Error.Message to AWS's.

## Resolution
`AttachVolume` now reads `Device` against the EBS device-naming space AWS documents
(`crate::state::ebs_device_name_is_valid`: an optional `/dev` directory, the `sd` or `xvd` spelling,
the letter naming the device, and then nothing, the second letter of the extended `xvd[b-c][a-z]`
names, or a partition number 1–15) and refuses a value outside it with AWS's sentence
(`crate::state::invalid_ebs_device_name`), before any attachment point of the instance is read. The
occupancy refusal keeps its own wording, so the two classes stay distinct under the one error code.
