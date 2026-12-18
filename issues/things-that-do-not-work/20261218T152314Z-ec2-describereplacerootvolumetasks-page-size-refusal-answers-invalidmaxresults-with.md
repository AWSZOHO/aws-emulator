Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-replace-root-volume-tasks-max-results-bounds
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-replace-root-volume-tasks-max-results-bounds
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeReplaceRootVolumeTasks|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeReplaceRootVolumeTasks|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 663a23f6f1872870c123c53f1c11686772673f0d

# ec2 DescribeReplaceRootVolumeTasks page-size refusal answers InvalidMaxResults with emulator wording

> _Note: this issue was identified against the code base at commit `663a23f6f1872870c123c53f1c11686772673f0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplaceRootVolumeTasks

## Description
1 cause. An out-of-range MaxResults on DescribeReplaceRootVolumeTasks is refused with EC2's generic pagination refusal instead of the refusal this operation actually emits.

Cause 1 of 1: DescribeReplaceRootVolumeTasks MaxResults above its ceiling.
  AWS: HTTP 400 with $.Response.Errors.Error.Code 'InvalidParameterValue' and Message 'Maximum page size cannot exceed 50.' (recorded behavior; the operation declares no modelled errors, so the refusal arrives in EC2's query error body). Smithy (services/service-com-amazonaws-ec2-amazonec2): DescribeReplaceRootVolumeTasks.MaxResults targets DescribeReplaceRootVolumeTasksMaxResults with @range min 1 max 50, and the operation is @paginated with pageSize MaxResults. In that message the whole sentence is fixed text and the only variable part is the documented ceiling (50), which comes from the member's @range — the rejected value is NOT part of AWS's sentence.
  Emulator: HTTP 400 with Error.Code 'InvalidMaxResults' and Message 'Value ( <requested> ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 50.' — a canned pagination body that interpolates the request's value and names the wire member in lower camel case.
  Why: a client branching on Error.Code sees a code EC2 does not return for this operation and cannot map the refusal to the parameter it sent; a client surfacing the message shows a rule worded differently from AWS's, and 'smaller than or equal to' is not AWS's phrasing.
  Fix: DescribeReplaceRootVolumeTasks' input validation / the pagination refusal serializer, which must carry this operation's own code and sentence rather than the shared InvalidMaxResults body.
  Traces: ec2-describe-replace-root-volume-tasks-max-results-bounds#task#8

Open issues on the same family of faults that do NOT cover this cluster (none carries its replay key): 20261217T094653Z-ec2-page-size-refusals-answer-invalidmaxresults-instead-of.md, 20261217T094653Z-ec2-page-size-ceiling-refusals-reuse-one-canned.md, 20261217T064940Z-ec2-pagination-refusals-carry-a-canned-invalidmaxresults-body.md and 20261217T064940Z-ec2-maxresults-floor-and-page-size-refusals-answer.md.

## Evidence
Replay of simparity-wire-aws-v1: fixture ec2-describe-replace-root-volume-tasks-max-results-bounds step task#8 — status 400 expected and 400 returned, but $.Response.Errors.Error.Code expected 'InvalidParameterValue', got 'InvalidMaxResults', and $.Response.Errors.Error.Message expected 'Maximum page size cannot exceed 50.', got 'Value ( 51 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 50.' (51 being the value that step sends). Single-step cluster, no owning issue and no stub.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Call DescribeReplaceRootVolumeTasks with MaxResults set above the modelled ceiling of 50 (the fixture step sends 51). 3. Read $.Response.Errors.Error.Code and $.Response.Errors.Error.Message from the 400 response: AWS answers InvalidParameterValue / 'Maximum page size cannot exceed 50.'; the emulator answers InvalidMaxResults with the canned maxResults sentence.
