Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-ipv6-pools-max-results-range-bounds
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-ipv6-pools-max-results-range-bounds
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeIpv6Pools|2xx->4xx|$.DescribeIpv6PoolsResponse
Issue-Key: ec2|DescribeIpv6Pools|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ab82895368450699864b313243502a1339d43f2d

# EC2 DescribeIpv6Pools answers HTTP 400 for an in-range MaxResults request

> _Note: this issue was identified against the code base at commit `ab82895368450699864b313243502a1339d43f2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeIpv6Pools

## Description
Cause 1 of 1: DescribeIpv6Pools rejects a well-formed request whose MaxResults is inside the modeled range, instead of returning the (empty) pool set.

AWS: Smithy: DescribeIpv6Pools input MaxResults targets Ipv6PoolMaxResults with @range(min 1, max 1000); the operation is @paginated(inputToken NextToken, outputToken NextToken, items Ipv6Pools, pageSize MaxResults) and declares no modeled error, so a MaxResults inside 1..1000 is accepted. The recording answers HTTP 200 with DescribeIpv6PoolsResponse carrying requestId and an empty ipv6PoolSet.
Emulator: answers HTTP 400 and no DescribeIpv6PoolsResponse body at all ($.DescribeIpv6PoolsResponse: missing). The replay detail records the status only, so the emulator's error code and message for this refusal are not captured; a 400 for a request inside the modeled range is the defect regardless of which code it carries. Hypothesis: the handler's MaxResults bound check is off by one at the range boundary (the fixture walks the min/max bounds of the range) and rejects the boundary value AWS accepts.
Why: a client that pages with the documented maximum page size (or the minimum, 1) has its first call refused with a client error; no IPv6 pool data is retrievable at that page size even though the request is valid per the model, and SDK retry logic will not recover a 4xx.
Fix: the DescribeIpv6Pools handler's input validation in services/service-com-amazonaws-ec2-amazonec2/src/ops/ must accept MaxResults values within @range(1, 1000) and answer 200 with ipv6PoolSet (empty when no pools exist), reserving the refusal for values outside the range.
Traces: ec2-describe-ipv6-pools-max-results-range-bounds#task#5.

No open issue is reported as owning this cluster.

## Evidence
Replay verdict mismatch for ec2-describe-ipv6-pools-max-results-range-bounds step task#5: status: expected 200, got 400; $.DescribeIpv6PoolsResponse: missing (expected {'requestId': <per-run request id>, 'ipv6PoolSet': ''}, got None). The requestId is a per-run value; the requirement is the 200 status and the presence of DescribeIpv6PoolsResponse with an ipv6PoolSet element.

## Steps to Reproduce
1. Boot the emulator and replay fixture ec2-describe-ipv6-pools-max-results-range-bounds.
2. Step task#5 issues DescribeIpv6Pools (ec2Query POST to /, Action=DescribeIpv6Pools) with a MaxResults value at the bound of the modeled 1..1000 range.
3. The emulator answers HTTP 400 with no DescribeIpv6PoolsResponse body where the recording answers HTTP 200 with requestId and an empty ipv6PoolSet.
