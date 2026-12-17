Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-icc-reference-invalidation-settles-completed
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-icc-reference-invalidation-settles-completed
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|GetDistribution|2xx->2xx|$.Distribution.InProgressInvalidationBatches
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# CloudFront GetDistribution still reports InProgressInvalidationBatches 1 after the invalidation completes

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistribution

## Description
Cause 1 of 1: the per-distribution in-progress invalidation counter is never decremented when an invalidation settles.
AWS: Smithy Distribution.InProgressInvalidationBatches is a required integer documented as 'The number of invalidation batches currently in progress'. Once an invalidation's Status reaches 'Completed' it is no longer in progress, so the recording shows GetDistribution reporting 0 at the step that follows the invalidation settling.
Emulator: GetDistribution answers 200 with InProgressInvalidationBatches 1 — the count is incremented at CreateInvalidation and never reduced when the invalidation is marked Completed.
Why: a client that gates on the distribution being quiet before issuing the next invalidation (or before a deployment step) waits forever, and the emulator will eventually refuse further invalidations with TooManyInvalidationsInProgress for invalidations that have all finished.
Fix: the invalidation state transition in the cloudfront service crate must decrement the owning distribution's in-progress batch count when an invalidation moves to Completed (equivalently, GetDistribution must derive the count from the invalidations whose Status is not Completed).
Traces: cloudfront-icc-reference-invalidation-settles-completed#task#3.

## Evidence
Cluster service=cloudfront|GetDistribution|status=200->200|keys=$.Distribution.InProgressInvalidationBatches (cloudfront-icc-reference-invalidation-settles-completed#task#3): "$.Distribution.InProgressInvalidationBatches: value_mismatch (expected '0', got '1')". The preceding steps of the fixture create an invalidation and observe it settle to Status 'Completed'.

## Steps to Reproduce
1. Replay fixture cloudfront-icc-reference-invalidation-settles-completed: create a distribution, POST an invalidation, read it back until Status is 'Completed'. 2. At step task#3, GET /2020-05-31/distribution/<DistributionId> — expect Distribution.InProgressInvalidationBatches 0, observe 1.
