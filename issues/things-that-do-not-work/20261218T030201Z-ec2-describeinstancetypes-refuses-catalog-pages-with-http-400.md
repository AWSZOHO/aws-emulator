Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c9gd-m5zn
Issue-Step: task#27
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c9gd-m5zn ec2-catalog-describe-instance-types-p5e-r8id ec2-catalog-describe-instance-types-r8idb-z1d ec2-catalog-describe-instance-types-c1-c9g
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->4xx|$.DescribeInstanceTypesResponse
Issue-Key: ec2|DescribeInstanceTypes|2xx->4xx|status
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.12xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.16xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.2xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.4xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.8xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.large"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.medium"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.metal"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].autoRecoverySupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].ebsInfo.ebsOptimizedInfo.maximumIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-24xl"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].autoRecoverySupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.ebsCardSet
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.ebsOptimizedInfo.maximumIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].ebsInfo.maximumEbsCards
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].networkInfo.efaInfo.maximumEfaInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].networkInfo.maximumNetworkCards
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].networkInfo.networkCards.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8gn.metal-48xl"].processorInfo.sustainedClockSpeedInGhz
Issue-Related: 20261207T145149Z-ec2-describeinstancetypes-serves-wrong-instance-type-catalog-attributes.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ab82895368450699864b313243502a1339d43f2d

# EC2 DescribeInstanceTypes refuses catalog pages with HTTP 400 and serves wrong row attributes

> _Note: this issue was identified against the code base at commit `ab82895368450699864b313243502a1339d43f2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
Three net-new DescribeInstanceTypes catalog causes: a page of the catalog is refused outright with HTTP 400 instead of being served, and two rows of the catalog carry attribute values that diverge from the recording.

Cause 1 of 3: DescribeInstanceTypes answers HTTP 400 for catalog pages that AWS answers with 200.
  AWS: Smithy: DescribeInstanceTypes returns DescribeInstanceTypesResult (instanceTypeSet + requestId) and declares no modeled error for the request shapes used here; the recording shows HTTP 200 carrying instanceTypeSet.item rows (e.g. a row with instanceType 'i9g.12xlarge', memoryInfo.sizeInMiB '393216', networkPerformance '75 Gigabit'). Recorded behavior only for the specific page contents.
  Emulator: answers HTTP 400 and no DescribeInstanceTypesResponse body at all ($.DescribeInstanceTypesResponse: missing). The divergence detail captures the status only, so the emulator's error code/message for this refusal is not recorded in the replay output; whatever it is, a 400 for a request AWS serves is the defect. Hypothesis: the request names instance types the emulator's catalog does not know, and the handler refuses the whole call instead of serving the rows it is asked for.
  Why: a client enumerating the instance-type catalog gets a hard client-error for a well-formed request; pagination/enumeration aborts and no instance type data is obtained at all, rather than degrading on one attribute.
  Fix: the DescribeInstanceTypes handler (services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_instance_types.rs) must serve 200 with the catalog rows for these pages instead of rejecting the request; the missing rows belong in its catalog table.
  Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#27 (representative). The same cluster also covers c9gd-m5zn#task#28, p5e-r8id#task#5, r8idb-z1d#task#12, r8idb-z1d#task#34, r8idb-z1d#task#35.

Cause 2 of 3: r6g.* rows report currentGeneration='true' where the recording has 'false'.
  AWS: Smithy: InstanceTypeInfo.CurrentGeneration — "Indicates whether the instance type is current generation." The per-type value is recorded behavior only: the corpus records 'false' for r6g.medium/large/xlarge/2xlarge/4xlarge/8xlarge/12xlarge/16xlarge/metal.
  Emulator: returns 'true' for every r6g size (value_mismatch, expected 'false', got 'true') on a 200 response.
  Why: generation-based filtering and selection treat a previous-generation family as current.
  Fix: same catalog table as above — carry currentGeneration per instance type.
  Traces: ec2-catalog-describe-instance-types-p5e-r8id#task#16.

Cause 3 of 3: c8gn rows carry wrong EBS/network/vCPU attributes.
  AWS: recorded behavior only. The recording has, for c8gn.metal-48xl, autoRecoverySupported 'true', ebsInfo.attachmentLimitType 'dedicated', an ebsInfo.ebsCardSet with two ebsCard entries, and ebsOptimizedInfo baseline/maximum bandwidth 120000 Mbps / 480000 IOPS / 15000.0 MBps; it also enumerates c8gn.48xlarge vCpuInfo.validCores as the full even-core list and populates per-card network fields for c8gn.metal-24xl (flexibleEnaQueuesSupport, enaSrdSupported, maximumNetworkInterfaces, defaultEnaQueueCountPerInterface, maximumEnaQueueCount, maximumEnaQueueCountPerInterface, additionalFlexibleNetworkInterfaces, networkPerformance, peakBandwidthInGbps).
  Emulator: answers 200 but reports autoRecoverySupported 'false', attachmentLimitType 'shared', omits ebsInfo.ebsCardSet entirely, and reports ebsOptimizedInfo baseline/maximum 40800 Mbps / 180000 IOPS / 5100.0 MBps; the per-card ENA-queue and flexible-interface members are missing or wrong and validCores is collapsed.
  Why: capacity and EBS/network planning clients read these members to size volumes, interfaces and ENA queues; a client that trusts them attaches or requests resources the described type cannot support, and ENA-queue admission checks on the launch path are computed from values that do not match the catalog AWS publishes.
  Fix: same catalog table — the c8gn rows (metal-24xl, metal-48xl, 48xlarge) need their recorded EBS card/optimized-info, per-network-card and validCores values.
  Traces: ec2-catalog-describe-instance-types-c1-c9g#task#26.

The open catalog issues (20261218T014115Z-ec2-describeinstancetypes-instance-type-catalog-data-diverges-from.md, 20261202T035921Z-ec2-describeinstancetypes-catalog-rows-diverge-per-instance-family-absent.md, 20261214T092347Z-ec2-describeinstancetypes-validcores-enumeration-and-per-card-ena.md) own other clusters; the replay reports these three as owned by no open issue.

## Evidence
Cause 1: status: expected 200, got 400; $.DescribeInstanceTypesResponse: missing (expected a body with requestId and instanceTypeSet.item including instanceType 'i9g.12xlarge', got None). Cluster affects 6 recorded steps across 3 fixtures.
Cause 2: $.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6g.12xlarge"].currentGeneration: value_mismatch (expected 'false', got 'true'); same for r6g.medium/large/xlarge/2xlarge/4xlarge/8xlarge/16xlarge/metal.
Cause 3: item[instanceType="c8gn.metal-48xl"].autoRecoverySupported: expected 'true', got 'false'; .ebsInfo.attachmentLimitType: expected 'dedicated', got 'shared'; .ebsInfo.ebsCardSet: missing (expected two ebsCard entries, got None); .ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps: expected '120000', got '40800'; .baselineIops: expected '480000', got '180000'; .baselineThroughputInMBps: expected '15000.0', got '5100.0'; maximum* likewise; plus c8gn.48xlarge vCpuInfo.validCores and c8gn.metal-24xl per-network-card members.

## Steps to Reproduce
1. Boot the emulator and replay fixture ec2-catalog-describe-instance-types-c9gd-m5zn.
2. At step task#27 the DescribeInstanceTypes call that the recording answers 200 comes back 400 with no response body.
3. Replay ec2-catalog-describe-instance-types-p5e-r8id step task#16 and compare instanceTypeSet.item[].currentGeneration for the r6g family (emulator 'true', recording 'false').
4. Replay ec2-catalog-describe-instance-types-c1-c9g step task#26 and compare the c8gn rows' ebsInfo/networkInfo/vCpuInfo members against the recording.
