Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-microvms.image-tag-edits-agree-across-both-read-paths
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms.image-tag-edits-agree-across-both-read-paths|run#11|AssertionError|assert ver.get("tags") == {"sim2real-origin": "create"}, (
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 9ae98e2e63135a328e159c195e147031a1abaf83

# GetMicrovmImageVersion omits the create-time tags the minted version inherits from its image

> _Note: this issue was identified against the code base at commit `9ae98e2e63135a328e159c195e147031a1abaf83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovmImageVersion

## Description
One root cause, filed as one issue.

Cause 1 of 1: GetMicrovmImageVersion's 200 body omits the `tags` member for the version a CreateMicrovmImage minted with tags.

AWS: Smithy: GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, success 200); output member `GetMicrovmImageVersionOutput$tags`, target `Tags` (a map), optional. CreateMicrovmImage accepts an input `tags` map and echoes it on its 201 response alongside the `imageVersion` it minted. The model does not state WHERE a version's reported tag set comes from, so for the sourcing rule: recorded behavior only — the recording shows the version minted by a tagged create reporting that same create-time tag set on its own projection (a version has no ARN of its own and the tagging operations address image ARNs only, so the tag set associated with a version is the tag set of the image resource holding it). Status 200 agrees on both sides; only `tags` diverges. No status, error code or error message diverges here.

Emulator: CreateMicrovmImage(name=..., tags={<one key/value pair>}) is accepted and echoes those tags; ListTags and GetMicrovmImage both report them on the image. GetMicrovmImageVersion(imageIdentifier=<image arn>, imageVersion=<the version the create returned>) then answers 200 with NO `tags` member at all, so the client reads `None`. The replay fails with `AssertionError: the version minted by the create carries tags None, expected the image's create-time tags`. The cause is in state, not the serializer: a version record's tag map is defined as disjoint from its image's and documented to start empty ("a minted version starts with none and every projection of it reports no `tags` member until something tags the version itself"), while the tagging operations only accept image ARNs — so the map is empty for every version that can ever exist, and the projection helper omits an empty map.

Why: a client reads `tags` off a version projection to learn the tag set governing that version — cost allocation, ownership/environment attribution and tag-based access-control gates are decided from it. Against this emulator every version looks untagged even immediately after a create that supplied tags, so the client re-tags, fails a "must be tagged" gate, or drops the version from a tag-filtered inventory; against AWS the same code sees the create-time tag set. It also makes the two documented read paths disagree: the image reports the tags, its own freshly minted version reports none.

Fix: the version record's tag projection in this service's state — the `MicrovmImageVersion::tags` field and the rule that fills it from the image resource holding the version (and from the create's `tags` when the version is minted), not the GetMicrovmImageVersion handler's serializer, which already writes the member whenever the stored map is non-empty.

Traces: behavioral check `lambda-microvms.image-tag-edits-agree-across-both-read-paths` (mismatch). Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs lines 1661-1668 (`MicrovmImageVersion::tags` and the comment fixing it empty).

Relation to open issues (neither covers this check; the suite did not mark this failure as owned or already filed): 20261212T061855Z-lambda-microvm-image-version-projections-omit-the-version-s.md carries the wire replay key `lambda|UpdateMicrovmImageVersion|2xx->2xx|$.tags` for UpdateMicrovmImageVersion and 20261212T061855Z-lambda-microvms-listing-rows-misreport-a-microvm-image-version-s.md covers listing rows; this check is grounded in GetMicrovmImageVersion on the create path and carries neither key. 20261209T130605Z (version-absence/port-range refusal statuses), 20261107T201003Z (MicroVM endpoint TLS certificate) and 20261109T152104Z (CloudFormation AWS::Lambda::MicrovmImage resource type) are unrelated. A fix that sources a version's tag set from its image would plausibly close all three tag issues at once.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 41/44 passed; service lambda-microvms 39/40, failing check `image-tag-edits-agree-across-both-read-paths` (verdict mismatch).

Replay output:
  File "check_lambda_microvms_image_tag_edits_agree_across_both_read_paths.py", line 41, in run
    assert ver.get("tags") == {"sim2real-origin": "create"}, (
  AssertionError: the version minted by the create carries tags None, expected the image's create-time tags

Expected (AWS): GetMicrovmImageVersion returns 200 with a `tags` map equal to the tag set associated with the version's image at that moment — here the tag set the create supplied. The key/value pair in the check (`sim2real-origin` -> `create`) is the run's own data filling the template; the requirement is that the associated tag set is reported.
Actual (emulator): 200 with no `tags` member in the body (botocore surfaces it as absent), for every version.

The same run shows ListTags(Resource=<image arn>) and GetMicrovmImage(...).tags both already reporting the create-time tags, so the image-level tag store is correct and only the version projection diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. ListManagedMicrovmImages and take a managed base image ARN; create an IAM build role.
3. CreateMicrovmImage(name=<unique>, baseImageArn=<base>, buildRoleArn=<role>, codeArtifact={uri: s3://.../code.zip}, tags={<one key>: <one value>}). Note the returned `imageArn` and `imageVersion`; the 201 echoes the tags.
4. Confirm ListTags(Resource=<imageArn>) and GetMicrovmImage(imageIdentifier=<imageArn>).tags both report that tag set.
5. Call GetMicrovmImageVersion(imageIdentifier=<imageArn>, imageVersion=<imageVersion>) and inspect the 200 body: the emulator writes no `tags` member, where AWS reports the tag set associated with the version.
6. After the fix, re-replay behavioral check `lambda-microvms.image-tag-edits-agree-across-both-read-paths`; the version projection must report the image's create-time tags, and must keep agreeing with ListTags/GetMicrovmImage across the subsequent TagResource and UntagResource edits.
