Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-ena-queue-count-attach-and-modify-on-m6i-large
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-ena-queue-count-attach-and-modify-on-m6i-large ec2-get-spot-placement-scores-instance-type-count-bound ec2-spot-placement-scores-max-results-outside-range-accepted ec2-network-performance-data-query-enum-values
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeNetworkInterfaces|2xx->2xx|$.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.status
Issue-Key: ec2|AttachNetworkInterface|2xx->4xx|$.AttachNetworkInterfaceResponse
Issue-Key: ec2|AttachNetworkInterface|2xx->4xx|status
Issue-Key: ec2|DescribeNetworkInterfaces|2xx->2xx|$.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.attachment.attachmentId
Issue-Key: ec2|DescribeNetworkInterfaces|2xx->2xx|$.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.attachment.enaQueueCount
Issue-Key: ec2|GetSpotPlacementScores|2xx->4xx|$.GetSpotPlacementScoresResponse
Issue-Key: ec2|GetSpotPlacementScores|2xx->4xx|status
Issue-Key: ec2|GetAwsNetworkPerformanceData|2xx->4xx|$.GetAwsNetworkPerformanceDataResponse
Issue-Key: ec2|GetAwsNetworkPerformanceData|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 network-interface attachment state and ENA queue counts are not maintained

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNetworkInterfaces

## Description
5 causes around network-interface attachment and two reads that refuse a request AWS answers 200.

Cause 1 of 5: DescribeNetworkInterfaces reports a detached interface as in-use.
  AWS: status 'available' once the interface is detached.
  Emulator: status 'in-use'.
  Why: the client's wait-for-available never completes and the interface cannot be re-attached.
  Fix: the network-interface status transition on detach.
  Traces: ec2-ena-queue-count-attach-and-modify-on-m6i-large#task#7

Cause 2 of 5: AttachNetworkInterface refuses the re-attach.
  AWS: 200 with attachmentId and networkCardIndex '0'.
  Emulator: 400, no AttachNetworkInterfaceResponse.
  Why: the consequence of cause 1 — an interface AWS allows to be attached cannot be.
  Fix: AttachNetworkInterface's precondition on interface status.
  Traces: ec2-ena-queue-count-attach-and-modify-on-m6i-large#task#8

Cause 3 of 5: the attachment's enaQueueCount is not the requested one.
  AWS: attachment.enaQueueCount reflects the value set on attach/modify (2 in this step) and the attachment id is the one the attach returned.
  Emulator: enaQueueCount 4 — the instance-type default — and a freshly minted attachment id.
  Why: ModifyNetworkInterfaceAttribute's ENA queue count is dropped, so the queue configuration a client reads back is not the one it set.
  Fix: the attachment state (enaQueueCount) and its reuse of the existing attachment id.
  Traces: ec2-ena-queue-count-attach-and-modify-on-m6i-large#task#9

Cause 4 of 5: GetSpotPlacementScores refuses a legal request.
  AWS: 200 with spotPlacementScoreSet.item {region, score}.
  Emulator: 400, no GetSpotPlacementScoresResponse.
  Why: a legal instance-type list (and a MaxResults the recording accepts) is refused, so no placement score is obtainable.
  Fix: GetSpotPlacementScores validation.
  Traces: ec2-get-spot-placement-scores-instance-type-count-bound#task#2

Cause 5 of 5: GetAwsNetworkPerformanceData refuses a legal query.
  AWS: 200 with dataResponseSet.item {source, destination, metric 'aggregate-latency', period 'five-minutes', statistic 'p99', metricPointSet}.
  Emulator: 400, no GetAwsNetworkPerformanceDataResponse.
  Fix: GetAwsNetworkPerformanceData validation/handler.
  Traces: ec2-network-performance-data-query-enum-values#task#3

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 5 mismatch clusters). Representative: fixture ec2-ena-queue-count-attach-and-modify-on-m6i-large step task#7 — expected $.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.status 'available', actual 'in-use'. task#8: AttachNetworkInterface expected 200 with attachmentId/networkCardIndex, actual 400. task#9/#11/#15: attachment.enaQueueCount expected '2', actual '4'. GetSpotPlacementScores and GetAwsNetworkPerformanceData: expected 200 with their result sets, actual 400.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Attach an ENI to an m6i.large, detach it, poll DescribeNetworkInterfaces for status 'available', re-attach, set the ENA queue count and read attachment.enaQueueCount; separately call GetSpotPlacementScores and GetAwsNetworkPerformanceData as the cited steps do.
