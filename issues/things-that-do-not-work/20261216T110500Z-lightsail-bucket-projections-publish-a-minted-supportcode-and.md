Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-bucket-created-at-epoch-seconds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-bucket-created-at-epoch-seconds lightsail-bucket-instance-access-grant-and-revoke
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|CreateBucket|2xx->2xx|$.bucket.supportCode
Issue-Key: lightsail|CreateBucket|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|GetBuckets|2xx->2xx|$.buckets[*].supportCode
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 055b4ad37dfc284179171f8d5f229d35ae98d6f4

# lightsail bucket projections publish a minted supportCode and echo the bucket name as operationDetails

> _Note: this issue was identified against the code base at commit `055b4ad37dfc284179171f8d5f229d35ae98d6f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket, GetBuckets

## Description
2 net-new wire causes, both service=lightsail, both HTTP 200 vs 200 body-value divergences that share ONE fault: the lightsail bucket record is written with members the emulator MINTS locally instead of the forms AWS publishes - a support code assembled from the caller's account id and the bucket's own name, and an Operation whose operationDetails echoes the bucket name the request already named in resourceName. The HTTP status and the response structure are correct in both cases; only the member VALUES are of a form AWS never serves. A fixer MUST close BOTH causes below before submitting.

Cause 1 of 2: CreateBucket returns a bucket whose supportCode is '<account id>/<bucket name>' and an Operation whose operationDetails is the bucket name (fixture lightsail-bucket-created-at-epoch-seconds, step task#1).
AWS: Smithy Bucket.supportCode (target NonEmptyString, pattern \S) - "The support code for a bucket. Include this code in your email to support when you have questions about a Lightsail bucket. This code enables our support team to look up your Lightsail information." It is an OPAQUE support-lookup code, not a composition of caller-visible identifiers. Smithy Operation.operationDetails (target string) - "Details about the operation (Debian-1GB-Ohio-1)", while the resource the operation acted on is already reported separately in Operation.resourceName (ResourceName) and Operation.resourceType (ResourceType). The fixture asserts the SHAPE of both members rather than any literal (the expected side of each is the shape placeholder '<shaped-not-asserted>'), and the emulator's values fail that assertion: AWS's support code is not '<account id>/<resource name>' and AWS's operationDetails for a bucket create is not the bucket's own name. Hypothesis: AWS carries a detail token in operationDetails, as the model's own example shows, and leaves the name to resourceName.
Emulator: $.bucket.supportCode is the 12-digit account id, a '/', and the bucket's name (this replay '111122223333/sim2real-probe-lsbk-f96a32db'), and $.operations[0].operationDetails is the request's bucketName (this replay 'sim2real-probe-lsbk-f96a32db'). The account id and the generated bucket name are per-run values - the requirement is the FORM of the support code and the fact that operationDetails is not a copy of resourceName.
Emulator status/codes: 200, no error code or error message is involved in either cause.
Why: a client that stores, displays or forwards a bucket's support code records a value in a form AWS never issues, so the code cannot be used to look the bucket up and anything treating it as account-independent breaks; a client that reads operationDetails to learn what the operation did gets back the resource name it already had, so bucket operation history carries no detail and the two modelled members collapse into one.
Fix: the bucket record written by CreateBucket in the lightsail service's state module must use the shared support-code helper's AWS form rather than composing account id and bucket name, and the Operation builder used by the bucket handlers must populate operationDetails from the operation's detail rather than echoing the request's bucketName.
Traces: lightsail-bucket-created-at-epoch-seconds#task#1.

Cause 2 of 2: GetBuckets serves the same minted supportCode on the listed bucket (fixture lightsail-bucket-created-at-epoch-seconds, step task#2).
AWS: as cause 1 - Smithy Bucket.supportCode is the opaque support-lookup code, whose SHAPE the fixture asserts.
Emulator: $.buckets[0].supportCode is '<account id>/<bucket name>' (this replay '111122223333/sim2real-probe-lsbk-f96a32db'), failing the shape assertion. The list read serves the stored record verbatim, so this is the same written value surfacing on the read path.
Why: identical to cause 1 - a support code in a form AWS never issues is unusable for support lookup, and it is the form every bucket inventory reader will persist.
Fix: as cause 1, in the bucket record's support-code construction; the GetBuckets projection then serves the corrected stored value unchanged. This is a separate replay cluster, on separate steps (it also covers lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8 and #task#10), and must be re-replayed after the fix.
Traces: lightsail-bucket-created-at-epoch-seconds#task#2, plus lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8 and #task#10 in the same cluster.

Both clusters are 200 vs 200 body-value divergences: no HTTP status, error code or error message diverged for CreateBucket or GetBuckets in this sweep, so no message-text requirement is at stake here.

Open issues that describe this fault family in prose but do NOT carry these replay keys, so neither gates these steps (both clusters are reported with owned_by empty and stub_path empty): 20261213T213856Z-lightsail-read-projections-mint-identity-codes-and-local.md (minted supportCode on disks, key pairs, domains, TLS certificates and the SetResourceAccessForBucket operationDetails - not the bucket record itself or CreateBucket/GetBuckets), 20261212T164741Z-lightsail-response-projections-serve-locally-minted-member-values.md, 20261214T193330Z-lightsail-plural-list-projections-serve-minted-supportcode-fingerprint.md and 20261211T102908Z-lightsail-read-projections-diverge-from-aws-empty-container.md. Their recorded keys embed earlier runs' generated resource names, which differ every run, so these two clusters resolve to no owner and would otherwise be closed without being re-run. Fixing the shared support-code helper and the bucket Operation builder closes those issues' corresponding causes too.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: 71 fixtures replayed, steps_total 561, steps_passed 511, steps_mismatched 50, steps_errored 0, steps_blocked 0, score_pct 91.1, emulator_up true ("/__admin/health answered 200 and the :38903 data listener accepts"), bootstrap_signal false. 33 divergence clusters, every one service=lightsail; 29 are reported owned by open issues and none is stub-blocked. The 2 clusters below are net-new (owned_by empty, stub_path empty).

1. CreateBucket - lightsail-bucket-created-at-epoch-seconds#task#1, expected 200 / actual 200, verdict mismatch, affected_count 1. Divergence key: "service=lightsail|CreateBucket|status=200->200|keys=$.bucket.supportCode,$.operations[0].operationDetails". Detail: "$.bucket.supportCode: value_mismatch (expected '<shaped-not-asserted>', got '111122223333/sim2real-probe-lsbk-f96a32db')" and "$.operations[0].operationDetails: value_mismatch (expected '<shaped-not-asserted>', got 'sim2real-probe-lsbk-f96a32db')". The account id and the bucket name are this run's values; the requirement is that supportCode is AWS's opaque code and that operationDetails is not a copy of the operation's resourceName.

2. GetBuckets - lightsail-bucket-created-at-epoch-seconds#task#2, expected 200 / actual 200, verdict mismatch, affected_count 4 (also lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8, #task#10). Divergence key: "service=lightsail|GetBuckets|status=200->200|keys=$.buckets[0].supportCode". Detail: "$.buckets[0].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '111122223333/sim2real-probe-lsbk-f96a32db')" - the fixture asserts the member's SHAPE (hence the placeholder) and the '<account id>/<bucket name>' value fails it.

Model citations, from services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json: Bucket.supportCode -> NonEmptyString (pattern \S), "The support code for a bucket. Include this code in your email to support when you have questions about a Lightsail bucket. This code enables our support team to look up your Lightsail information."; Bucket.name -> BucketName (length 3-54, pattern ^[a-z0-9][a-z0-9-]{1,52}[a-z0-9]$); Operation.operationDetails -> string, "Details about the operation (Debian-1GB-Ohio-1)"; Operation.resourceName -> ResourceName; Operation.resourceType -> ResourceType.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and point a lightsail client at its data listener (the sweep's health probe answered 200 and the data listener accepted).
2. Replay corpus simparity-wire-aws-v1 and inspect the two steps under Traces: lightsail-bucket-created-at-epoch-seconds#task#1 and #task#2.
3. Cause 1 by hand: call CreateBucket with a fresh bucket name and a small bucket bundle, then read the response - bucket.supportCode is the caller's account id, '/', and the bucket name you just passed, and operations[0].operationDetails is that same bucket name while operations[0].resourceName already carries it.
4. Cause 2 by hand: call GetBuckets (with or without bucketName) and read the listed bucket - supportCode has the same '<account id>/<bucket name>' form, because the read serves the record CreateBucket wrote.
5. The same GetBuckets divergence reproduces on the bucket-access fixture's read-backs (lightsail-bucket-instance-access-grant-and-revoke steps task#6, task#8 and task#10), i.e. after SetResourceAccessForBucket grants and revokes.
