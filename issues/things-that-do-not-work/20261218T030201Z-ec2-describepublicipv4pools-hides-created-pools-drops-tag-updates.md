Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-public-ipv4-pool-tag-add-overwrite-remove
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-public-ipv4-pool-tag-add-overwrite-remove ec2-public-ipv4-pool-describe-max-results-bounds
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribePublicIpv4Pools|2xx->2xx|$.DescribePublicIpv4PoolsResponse.publicIpv4PoolSet
Issue-Key: ec2|DescribePublicIpv4Pools|2xx->2xx|$.DescribePublicIpv4PoolsResponse.publicIpv4PoolSet.item
Issue-Key: ec2|DescribePublicIpv4Pools|2xx->2xx|$.DescribePublicIpv4PoolsResponse.publicIpv4PoolSet.item.tagSet.item[key="stage"].value
Issue-Key: ec2|DescribePublicIpv4Pools|2xx->2xx|$.DescribePublicIpv4PoolsResponse.nextToken
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ab82895368450699864b313243502a1339d43f2d

# EC2 DescribePublicIpv4Pools hides created pools, drops tag updates and omits nextToken

> _Note: this issue was identified against the code base at commit `ab82895368450699864b313243502a1339d43f2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePublicIpv4Pools

## Description
Three net-new causes in the public IPv4 address-pool read path: a pool that exists in emulator state is not returned at all, a tag value overwritten on a pool is still served with its old value, and the paginated response omits nextToken when a further page exists.

Cause 1 of 3: a provisioned public IPv4 pool never appears in DescribePublicIpv4Pools.
  AWS: Smithy: DescribePublicIpv4Pools returns DescribePublicIpv4PoolsResult with publicIpv4PoolSet (list of PublicIpv4Pool: poolId, description, networkBorderGroup, poolAddressRangeSet, tagSet, totalAddressCount, totalAvailableAddressCount) and declares no error for this request; the recording shows the pool created earlier in the fixture being returned with its poolId, networkBorderGroup and tagSet.
  Emulator: answers 200 with an EMPTY publicIpv4PoolSet (type_mismatch: expected an item object, got ''), and the replay's poll gives up after 20 attempts with 0 items — the pool is never listed, so the divergence is not a timing artefact.
  Why: a client that provisions a pool and then reads it back (the standard create-then-describe flow, and every tag/BYOIP workflow built on it) concludes the pool does not exist; subsequent operations keyed on the described poolId are never attempted.
  Fix: the DescribePublicIpv4Pools handler/state read in services/service-com-amazonaws-ec2-amazonec2/src/ops/ — pools recorded in emulator state must be projected into publicIpv4PoolSet.
  Traces: ec2-public-ipv4-pool-tag-add-overwrite-remove#task#4 (representative; the cluster also covers task#6 of the same fixture).

Cause 2 of 3: a tag value overwritten with CreateTags is still served with the old value.
  AWS: recorded behavior only for the value: CreateTags on an existing key replaces that key's value, so the following DescribePublicIpv4Pools shows the new value; the recording has tagSet.item[key="stage"].value = 'final' after the overwrite.
  Emulator: still reports value 'initial' (value_mismatch, expected 'final', got 'initial') on a 200 response — the overwrite is dropped rather than replacing the existing key.
  Why: tag-driven clients (cost allocation, stage/environment routing, IaC drift detection) read a stale tag value and act on the pre-update state; an idempotent re-tag never converges.
  Fix: the tag-write path for public IPv4 pools (CreateTags applied to pool state) must replace the value of an existing key; the describe serializer then carries it.
  Traces: ec2-public-ipv4-pool-tag-add-overwrite-remove#task#9.

Cause 3 of 3: nextToken is omitted when the page is truncated by MaxResults.
  AWS: Smithy: DescribePublicIpv4Pools is @paginated(inputToken: NextToken, outputToken: NextToken, items: PublicIpv4Pools, pageSize: MaxResults) with MaxResults @range(min 1, max 10); when more pools remain than the page size, the response carries a nextToken the client passes back. The recording has a nextToken on this response.
  Emulator: answers 200 with $.DescribePublicIpv4PoolsResponse.nextToken missing (expected a token, got None).
  Why: a paginating client (aws ec2 describe-public-ipv4-pools, every SDK paginator) sees the first page as the last page and silently loses every pool beyond MaxResults.
  Fix: the DescribePublicIpv4Pools handler must emit nextToken whenever it truncates the pool list to MaxResults, and accept it back as the page cursor.
  Traces: ec2-public-ipv4-pool-describe-max-results-bounds#task#4.

No open issue is reported as owning any of these three clusters.

## Evidence
Cause 1 (ec2-public-ipv4-pool-tag-add-overwrite-remove#task#4, status 200 -> 200): $.DescribePublicIpv4PoolsResponse.publicIpv4PoolSet: type_mismatch (expected {'item': {'poolId': <pool id>, 'description': '', 'networkBorderGroup': <region>, 'poolAddressRangeSet': '', 'tagSet': {...3 tags...}, 'totalAddressCount': '0', 'totalAvailableAddressCount': '0'}}, got ''); $.DescribePublicIpv4PoolsResponse.publicIpv4PoolSet.item: poll: 0 item(s), not 1 after 20 attempt(s).
Cause 2 (task#9): $.DescribePublicIpv4PoolsResponse.publicIpv4PoolSet.item.tagSet.item[key="stage"].value: value_mismatch (expected 'final', got 'initial').
Cause 3 (ec2-public-ipv4-pool-describe-max-results-bounds#task#4): $.DescribePublicIpv4PoolsResponse.nextToken: missing (expected a continuation token, got None).
Pool ids, tag suffixes and the region in the recording are per-run values that fill the response template; the requirement is that the pool is listed, that the tag value equals the last value written, and that nextToken is present when the page is truncated.

## Steps to Reproduce
1. Boot the emulator and replay fixture ec2-public-ipv4-pool-tag-add-overwrite-remove.
2. After the pool is provisioned and tagged, step task#4 calls DescribePublicIpv4Pools: the emulator returns an empty publicIpv4PoolSet (polled 20 times) where the recording returns the pool with its three tags.
3. At step task#9, after CreateTags overwrites tag 'stage' with 'final', DescribePublicIpv4Pools still reports value 'initial'.
4. Replay fixture ec2-public-ipv4-pool-describe-max-results-bounds step task#4: DescribePublicIpv4Pools with MaxResults set (1..10) returns a truncated page without nextToken.
