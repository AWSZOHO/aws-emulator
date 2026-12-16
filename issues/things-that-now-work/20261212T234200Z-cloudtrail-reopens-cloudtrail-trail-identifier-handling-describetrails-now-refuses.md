Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.op-contract-describe-trails
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|DescribeTrails|CloudTrailARNInvalidException
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 1893fa4bb37663e724d3cd9f05a4e6ce386d1780

# REOPENS cloudtrail trail identifier handling: DescribeTrails now refuses a trailNameList entry AWS filters out, answering 400 CloudTrailARNInvalidException instead of 200 with an empty trailList

> _Note: this issue was identified against the code base at commit `1893fa4bb37663e724d3cd9f05a4e6ce386d1780`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTrails

## Description
REOPENS 20261209T100636Z-cloudtrail-trail-identifier-handling-malformed-arns-accepted-and.md: its fix left the call refused.

One cause.

Cause 1 of 1: DescribeTrails refuses the whole request for a trailNameList entry that is not readable as a CloudTrail ARN, where AWS treats it as a selector that matches nothing.

AWS: DescribeTrails is a SELECT operation over trailNameList. Smithy: DescribeTrailsRequest.trailNameList doc — "Specifies a list of trail names, trail ARNs, or both, of the trails to describe" and "If one or more trail names are specified, information is returned only if the names match the names of trails belonging only to the current Region and current account"; the operation models CloudTrailARNInvalidException (httpError 400, awsQueryError CloudTrailARNInvalid) and InvalidTrailNameException (httpError 400). Recorded behavior (behavioral check cloudtrail.op-contract-describe-trails, whose comment states the rule explicitly): an entry that is a malformed CloudTrail ARN — one with too few ARN segments to be read as an ARN at all, e.g. the four-segment form arn:<partition>:cloudtrail:<junk> — does NOT raise; it resolves to no trail and is simply filtered out of the result set, so the call succeeds with HTTP 200 and trailList == []. That is distinct from the entry form the earlier wire fixture recorded as a refusal (cloudtrail-describe-trails-malformed-trail-arn: a full six-segment CloudTrail ARN whose resource part is empty, arn:<partition>:cloudtrail:<region>:<account>:trail/), which IS read as an ARN and IS refused 400 CloudTrailARNInvalidException with Message "The ARN <arn> is invalid." (fixed text "The ARN " ... " is invalid.", the ARN copied verbatim from the request). The fix for that fixture widened the refusal to cover entries AWS never refuses.

Emulator: the call is refused — HTTP 400, error code CloudTrailARNInvalidException, Message "The ARN arn:aws:cloudtrail:bad is invalid." (fixed text "The ARN " ... " is invalid.", variable part the offending entry taken from the request). No trailList is returned at all, even though the other entries/state would have produced one.

Why: DescribeTrails is the discovery call clients make before deciding whether a trail exists. A client that passes a selector string the service cannot read as an identifier expects an empty (or narrowed) trailList and continues; instead it gets a 400 client error for the whole request, so a single unreadable selector in a batch destroys the answer for every other trail named in the same call, and code that distinguishes "no such trail" (empty selection) from "bad identifier" (4xx) takes the error branch where AWS took the success branch.

Fix: DescribeTrails' entry-classification seam — the per-entry rule the handler consumes (crate::state selected_key / the DescribeTrails-specific trail-name-list entry rule) must only raise CloudTrailARNInvalidException for an entry it actually reads AS a CloudTrail ARN whose resource part is unreadable; an entry that is not a readable ARN (too few segments) must narrow the selection and contribute nothing, as the handler's own earlier comment described, rather than failing the request.

Traces: behavioral check cloudtrail.op-contract-describe-trails (final assertion: describe_trails(trailNameList=["arn:aws:cloudtrail:bad"]) must return trailList == []). Code: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/describe_trails.rs lines 216-242 (the per-entry map_err that converts any rejection into a modeled refusal, branching on rejection.is_arn_syntax()).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

[error] cloudtrail.op-contract-describe-trails
botocore.errorfactory.CloudTrailARNInvalidException: An error occurred (CloudTrailARNInvalidException) when calling the DescribeTrails operation: The ARN arn:aws:cloudtrail:bad is invalid.

The check's earlier assertions all passed (a trail created with IncludeGlobalServiceEvents=false is described with the exact Name, S3BucketName, IncludeGlobalServiceEvents and HomeRegion, both scoped and unfiltered). It fails only on the last step:

    filtered = ct.describe_trails(trailNameList=["arn:aws:cloudtrail:bad"])["trailList"]
    assert filtered == [], f"expected malformed ARN to filter to [], got {filtered!r}"

Expected: HTTP 200, body {"trailList": []}, no error members.
Actual:   HTTP 400, error code CloudTrailARNInvalidException, Message "The ARN arn:aws:cloudtrail:bad is invalid." — the assertion is never reached because the call raises.

Contrast with the recorded refusal the fixed issue was grounded in (cloudtrail-describe-trails-malformed-trail-arn#task#1): there the entry is a full six-segment CloudTrail ARN with an empty resource part and 400 CloudTrailARNInvalidException IS correct. Both forms now take the same refusal path, so the fix for the first form broke the second.

The check is not marked ALREADY FILED and is not OWNED by any open issue.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. Create an S3 bucket with the CloudTrail bucket policy (s3:GetBucketAcl + s3:PutObject under AWSLogs/<account>/* for cloudtrail.amazonaws.com), then CreateTrail with S3BucketName=<bucket>, IncludeGlobalServiceEvents=false.
3. Call DescribeTrails with trailNameList=["arn:aws:cloudtrail:bad"] (any string starting with "arn:" that has too few segments to be a readable ARN).
   Expect: HTTP 200 with {"trailList": []} — the unreadable entry matches nothing and is filtered out.
   Observe: HTTP 400 with error code CloudTrailARNInvalidException and Message "The ARN arn:aws:cloudtrail:bad is invalid."
4. Re-check that the genuine refusal still holds: DescribeTrails with trailNameList=["arn:aws:cloudtrail:<region>:<account>:trail/"] must still answer 400 CloudTrailARNInvalidException "The ARN <arn> is invalid." — the fix must keep that refusal while letting step 3 succeed.
5. Equivalently, replay the behavioral suite and read the single failing cloudtrail check cloudtrail.op-contract-describe-trails.
