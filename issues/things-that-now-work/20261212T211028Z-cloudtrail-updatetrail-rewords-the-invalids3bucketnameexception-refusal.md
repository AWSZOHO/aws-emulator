Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-update-trail-invalid-s3-bucket-name
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-update-trail-invalid-s3-bucket-name cloudtrail-update-trail-s3-key-prefix-length-bound
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|UpdateTrail|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 6ef7c1ac40e5467e3c5ed5cb2abb24a027172ec2

# cloudtrail UpdateTrail rewords the InvalidS3BucketNameException refusal

> _Note: this issue was identified against the code base at commit `6ef7c1ac40e5467e3c5ed5cb2abb24a027172ec2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTrail

## Description
One net-new cause: UpdateTrail refuses an S3BucketName that is shorter than the service minimum with the right status and the right modeled error, but with an emulator-authored sentence instead of CloudTrail's wording.

Cause 1 of 1: UpdateTrail's InvalidS3BucketNameException message does not state the bucket-name rule that was broken.
AWS: Smithy UpdateTrail declares InvalidS3BucketNameException (errorKind client, httpError 400, awsQueryError code InvalidS3BucketName) - "This exception is thrown when the provided S3 bucket name is not valid." For a bucket name below the service minimum length the recorded response is 400 with __type InvalidS3BucketNameException and Message "S3 bucket name too short. Minimum allowed length: 3 characters. Specified name length: 2 characters." The fixed text of that template is "S3 bucket name too short. Minimum allowed length: ", " characters. Specified name length: ", " characters."; the variable parts are the service's minimum bucket-name length and the length of the S3BucketName supplied in the request (3 and 2 in the recording are that run's values, not part of the requirement).
Emulator: 400 with the same __type but Message "S3 bucket name <name> is not valid" - a single generic sentence that echoes the offending name and states neither the broken rule nor the two lengths. Status and error code already match; only the message diverges.
Why: the status and error code tell a client only that some bucket-name rule failed. A client or operator that surfaces, logs or matches the service's message (and anything that parses the lengths out of it to report which constraint was violated) sees text AWS never emits, so the remediation hint AWS gives - the name is too short, and by how much - is lost. The same handler path is reached by other UpdateTrail fixtures in the cluster, so every UpdateTrail bucket-name refusal is misworded, not just this one.
Fix: the S3 bucket-name validation used by UpdateTrail's input validation - the message template for the too-short case, built from the service minimum and the requested name's length (the same validator CreateTrail shares).
Traces: cloudtrail-update-trail-invalid-s3-bucket-name#task#6 (cluster also covers #task#7, #task#8 and cloudtrail-update-trail-s3-key-prefix-length-bound#task#4).

Related, but NOT covering this: open issue 20261209T100636Z-cloudtrail-trail-configuration-validation-invalid-inputs-accepted-and.md describes the same wording defect in its cause 7, yet the replay reports this cluster with an empty owned_by - that issue's replay keys cover cloudtrail|CreateTrail|4xx->4xx|$.Message and not cloudtrail|UpdateTrail|4xx->4xx|$.Message, so no filed replay pointer exercises this UpdateTrail cluster. It is filed here so the UpdateTrail step is re-replayed when the shared validator is fixed.

## Evidence
Replay of simparity-wire-aws-v1 (trace_set_id simparity-wire-aws-v1) against the emulator built from this checkout; score 97.4%, 12 mismatched steps, 8 divergence clusters.

Cluster service=cloudtrail|UpdateTrail|status=400->400|keys=$.Message, verdict=mismatch, stub_path empty, owned_by empty, affected_count 4:
- expected status 400, actual status 400 (match)
- $.Message expected "S3 bucket name too short. Minimum allowed length: 3 characters. Specified name length: 2 characters."
- $.Message actual   "S3 bucket name ab is not valid"
- affected steps: cloudtrail-update-trail-invalid-s3-bucket-name#task#6, #task#7, #task#8, cloudtrail-update-trail-s3-key-prefix-length-bound#task#4

Model evidence: smithy_query operation=UpdateTrail on services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/smithy-model/com-amazonaws-cloudtrail-cloudtrail-20131101.json lists InvalidS3BucketNameException with httpError 400 / awsQueryError code InvalidS3BucketName. The message wording itself is recorded behavior only (the model does not carry it).

## Steps to Reproduce
1. git_clone, then build and boot the emulator from this checkout.
2. Call replay_wire_corpus() and read the service=cloudtrail, operation=UpdateTrail cluster with divergence_key service=cloudtrail|UpdateTrail|status=400->400|keys=$.Message; representative step cloudtrail-update-trail-invalid-s3-bucket-name#task#6.
3. By hand: CreateTrail a trail, then UpdateTrail that trail with an S3BucketName shorter than the 3-character minimum (e.g. a 2-character name). The response is 400 InvalidS3BucketNameException in both cases; compare the Message against the recorded one - expect "S3 bucket name too short. Minimum allowed length: <minimum> characters. Specified name length: <len(S3BucketName)> characters.", observe "S3 bucket name <name> is not valid".
4. Re-replay cloudtrail-update-trail-invalid-s3-bucket-name#task#6 and cloudtrail-update-trail-s3-key-prefix-length-bound#task#4 to confirm the fix.
