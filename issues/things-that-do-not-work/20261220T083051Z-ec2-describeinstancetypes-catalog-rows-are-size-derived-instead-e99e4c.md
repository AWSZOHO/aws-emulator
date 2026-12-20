Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c9gd-m5zn
Issue-Step: task#23
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c9gd-m5zn ec2-catalog-describe-instance-types-m6a-p5
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.12xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.12xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.8xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.metal-24xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7ie.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7ie.metal-24xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7ie.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.24xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.3xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.48xlarge"].networkInfo.networkCards.item[*].defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.48xlarge"].networkInfo.networkCards.item[*].maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.6xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.large"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.metal-24xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.metal-24xl"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.metal-48xl"].networkInfo.networkCards.item[*].defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.metal-48xl"].networkInfo.networkCards.item[*].maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8ge.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7a.32xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7a.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7g.12xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7g.16xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7g.2xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7g.4xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7g.8xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7g.large"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7g.medium"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7g.metal"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7g.xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.48xlarge"].ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.48xlarge"].ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.4xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.4xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.8xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.large"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.large"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.large"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.medium"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.medium"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.medium"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.metal-24xl"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.metal-48xl"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.metal-48xl"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.metal-48xl"].ebsInfo.ebsOptimizedInfo.maximumBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.metal-48xl"].ebsInfo.ebsOptimizedInfo.maximumThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8a.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Related: 20261108T233403Z-ec2-describeinstancetypes-catalog-reports-synthesized-attributes-and-omits.md
Issue-Related: 20261206T073215Z-ec2-describeinstancetypes-validcores-collapse-and-name-derived-ebs.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 129d6a06bf6e85c35ddd8abd673a368617c1a816

# EC2 DescribeInstanceTypes catalog rows are size-derived instead of AWS's published hardware facts

> _Note: this issue was identified against the code base at commit `129d6a06bf6e85c35ddd8abd673a368617c1a816`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers HTTP 200 with the right rows but with attribute values the emulator derives from the instance size token rather than AWS's published per-type facts. About 40 net-new replay clusters across the ec2-catalog-describe-instance-types-* fixtures diverge this way and none of them is owned by an open issue (replay reports owned_by: [] for every one of them). The six causes below are grouped by the attribute family that is wrong; each names its own fixture and step.

AWS reference for all six: recorded behavior only - DescribeInstanceTypes publishes a fixed per-instance-type fact table, so the requirement is that each member reproduces the recorded value for that instance type. The Smithy model constrains only the shapes of these members, not their values.

Cause 1 of 6: vCpuInfo.validCores is a 1..N counter instead of AWS's published core list.
AWS: validCores lists the core counts the type actually supports (for m7a.32xlarge: 4, 6, 8, 10, 12, 14, 16, 32, 48, 64, 80, 96, 112, ...; for i7ie.48xlarge: 4, 6, 8, 10, 12, ... in steps of two).
Emulator: emits 1, 2, 3, 4, 5, ... - a plain ascending integer sequence of the same length, and on some types a longer one (extra trailing items where AWS's list has ended, e.g. m8a.8xlarge validCores item[11..] are 'extra').
Why: capacity planners and CPU-options validation read validCores to decide which CoreCount values are legal; every one of those decisions is wrong, and a client that offers the list to a user shows core counts the type cannot be launched with.
Fix: the instance-type catalog data in the ec2 crate (the table DescribeInstanceTypes projects), not the serializer - the values must be the recorded per-type lists.
Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#24 (i7ie.48xlarge), ec2-catalog-describe-instance-types-m6a-p5#task#8 (m7a.32xlarge, m7a.48xlarge).

Cause 2 of 6: networkInfo.networkCards baseline/peak bandwidth and networkPerformance are computed from the size token.
AWS: each type carries its published baselineBandwidthInGbps / peakBandwidthInGbps and the networkPerformance string AWS prints (e.g. i7i.8xlarge baselineBandwidthInGbps 25.0; i7i.12xlarge networkPerformance 'Up to 28 Gigabit' at the networkInfo level and 'Up to 28.12 Gigabit' on the network card).
Emulator: serves a linear-in-size derivation (i7i.8xlarge 18.75; i8ge.xlarge 6.25 where AWS publishes 4.2; i8ge.2xlarge 12.5 vs 8.4; i8ge.3xlarge 18.75 vs 12.5) and prints the unrounded quotient as the performance string ('Up to 28.125 Gigabit' in both places where AWS prints 'Up to 28 Gigabit' / 'Up to 28.12 Gigabit').
Why: the bandwidth figures and the human-readable performance string are what sizing tools and consoles display and compare; they are wrong for most types, and the two levels of networkPerformance are no longer allowed to differ as AWS has them.
Fix: the instance-type catalog data in the ec2 crate.
Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#23 (i7i family).

Cause 3 of 6: ebsInfo.attachmentLimitType and maximumEbsAttachments are wrong on metal types.
AWS: metal types publish attachmentLimitType 'dedicated' (i7i.metal-24xl, i7i.metal-48xl, i7ie.metal-24xl, i7ie.metal-48xl, i8ge.metal-24xl, i8ge.metal-48xl) and their own maximumEbsAttachments (m8a.metal-24xl: 64).
Emulator: answers 'shared' for every metal type and a derived attachment count (m8a.metal-24xl: 39).
Why: a client deciding how many EBS volumes it may attach, or whether the attachment budget is shared with the network cards, gets the wrong answer for every bare-metal type.
Fix: the instance-type catalog data in the ec2 crate.
Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#23, ec2-catalog-describe-instance-types-m6a-p5#task#13 (m8a family).

Cause 4 of 6: network-card topology (card count, per-card interfaces, ENA queue counts) is derived rather than published.
AWS: i8ge.metal-48xl publishes maximumNetworkInterfaces 24 with two cards of 12 interfaces each and defaultEnaQueueCountPerInterface 32.
Emulator: publishes maximumNetworkInterfaces 48 with two cards of 24 interfaces and defaultEnaQueueCountPerInterface 16 - the per-card split and the queue default are both computed from the size token.
Why: this is the same table the emulator's own RunInstances ENA-queue validation reads, so a wrong per-card interface and queue count makes both the catalog answer and the launch-time bound wrong.
Fix: the instance-type catalog data in the ec2 crate.
Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#26 (i8ge family).

Cause 5 of 6: processorInfo.sustainedClockSpeedInGhz is rounded/derived.
AWS: i8ge.metal-48xl sustainedClockSpeedInGhz 2.7.
Emulator: 2.8.
Why: clock speed is a published per-type fact clients compare across families when choosing a type.
Fix: the instance-type catalog data in the ec2 crate.
Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#26.

Cause 6 of 6: whole-family capability flags and EBS-optimized figures are invented for the m7g family.
AWS: m7g.* publishes currentGeneration 'false', enaSrdSupported 'false', flexibleEnaQueuesSupport 'unsupported', ipv4AddressesPerSecondaryInterface '0', and per-size ebsOptimizedInfo (m7g.large: baselineBandwidthInMbps 630, baselineIops 3600, baselineThroughputInMBps 78.75, maximumBandwidthInMbps 10000, maximumIops 40000, maximumThroughputInMBps 1250.0).
Emulator: answers 'true', 'true', 'supported', '10', and a derived EBS-optimized block (575 / 3000 / 71.875 / 4750 / 18750 / 593.75) for the same type, plus divergent networkPerformance, secondaryNetworkSupported, efaInfo/efaSupported, nitroEnclavesSupport, phcSupport and rebootMigrationSupport across the family.
Why: capability flags gate whole features (ENA Express, flexible ENA queues, EFA, Nitro Enclaves); answering 'supported' for a family AWS marks unsupported makes a client attempt configurations EC2 would refuse.
Fix: the instance-type catalog data in the ec2 crate.
Traces: ec2-catalog-describe-instance-types-m6a-p5#task#9 (m7g family).

Open issues that describe the same area but do NOT carry these replay keys (replay reports owned_by: [] for every cluster above), named here so a fixer can de-duplicate: 20261213T145534Z-ec2-describeinstancetypes-catalog-collapses-validcores-and-serves-wrong-hardware.md, 20261212T160736Z-ec2-reference-catalogs-for-instance-types-and-endpoint.md, 20261218T014115Z-ec2-describeinstancetypes-instance-type-catalog-data-diverges-from.md, 20261218T152314Z-ec2-describeinstancetypes-seven-catalog-pages-still-serve-wrong.md, 20261217T094653Z-ec2-instance-type-offering-and-endpoint-service-catalogs.md.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the built emulator, verdict=mismatch, service=ec2, status 200 vs 200 with value mismatches.

Cause 1 - ec2-catalog-describe-instance-types-c9gd-m5zn#task#24: instanceTypeSet.item[instanceType="i7ie.48xlarge"].vCpuInfo.validCores.item[0..] expected '4','6','8','10','12','14','16','18','20','22','24','26','28',... got '1','2','3','4','5','6','7','8','9','10','11','12','13',... ; ec2-catalog-describe-instance-types-m6a-p5#task#8: item[instanceType="m7a.32xlarge"].vCpuInfo.validCores expected '4','6','8','10','12','14','16','32','48','64','80','96','112',... got '1'..'13'...; m7a.48xlarge likewise. ec2-catalog-describe-instance-types-m6a-p5#task#13: m8a.8xlarge validCores item[4..10] expected 8,12,16,20,24,28,32 got 5,6,7,8,9,10,11 and item[11..] 'extra' (emulator emits values AWS does not).

Cause 2 - ec2-catalog-describe-instance-types-c9gd-m5zn#task#23: i7i.8xlarge networkCards.item.baselineBandwidthInGbps expected '25.0' got '18.75'; i7i.12xlarge networkCards.item.networkPerformance expected 'Up to 28.12 Gigabit' got 'Up to 28.125 Gigabit'; i7i.12xlarge networkInfo.networkPerformance expected 'Up to 28 Gigabit' got 'Up to 28.125 Gigabit'. task#26: i8ge.xlarge baselineBandwidthInGbps expected '4.2' got '6.25'; i8ge.2xlarge expected '8.4' got '12.5'; i8ge.3xlarge expected '12.5' got '18.75'.

Cause 3 - task#23: i7i.metal-24xl and i7i.metal-48xl ebsInfo.attachmentLimitType expected 'dedicated' got 'shared'; task#24: i7ie.metal-24xl / i7ie.metal-48xl same; task#26: i8ge.metal-24xl / i8ge.metal-48xl same; m6a-p5#task#13: m8a.metal-24xl ebsInfo.maximumEbsAttachments expected '64' got '39', m8a.metal-48xl attachmentLimitType diverges.

Cause 4 - task#26: i8ge.metal-48xl networkInfo.maximumNetworkInterfaces expected '24' got '48'; networkCards.item[0]/[1].maximumNetworkInterfaces expected '12' got '24'; networkCards.item[0]/[1].defaultEnaQueueCountPerInterface expected '32' got '16' (same shape on i8ge.48xlarge and i8ge.metal-24xl).

Cause 5 - task#26: i8ge.metal-48xl processorInfo.sustainedClockSpeedInGhz expected '2.7' got '2.8' (same on i8ge.48xlarge).

Cause 6 - ec2-catalog-describe-instance-types-m6a-p5#task#9: m7g.large currentGeneration expected 'false' got 'true'; enaSrdSupported expected 'false' got 'true'; flexibleEnaQueuesSupport expected 'unsupported' got 'supported'; ipv4AddressesPerSecondaryInterface expected '0' got '10'; ebsOptimizedInfo.baselineBandwidthInMbps expected '630' got '575'; baselineIops expected '3600' got '3000'; baselineThroughputInMBps expected '78.75' got '71.875'; maximumBandwidthInMbps expected '10000' got '4750'; maximumIops expected '40000' got '18750'; maximumThroughputInMBps expected '1250.0' got '593.75'; networkCards.item.baselineBandwidthInGbps expected '0.937' got '0.78'. The same key set recurs on m7g.medium/xlarge/2xlarge/4xlarge/8xlarge/12xlarge/16xlarge/metal.

The instance-type names and numbers above are the recorded catalog facts for those types, not per-run values: DescribeInstanceTypes publishes the same table on every call.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus; ~40 ec2-catalog-describe-instance-types-* clusters report verdict=mismatch at status 200.
3. Cause 1: replay ec2-catalog-describe-instance-types-c9gd-m5zn step task#24 and ec2-catalog-describe-instance-types-m6a-p5 step task#8; compare vCpuInfo.validCores per instance type.
4. Cause 2: replay ec2-catalog-describe-instance-types-c9gd-m5zn step task#23; compare networkInfo.networkCards.item.baselineBandwidthInGbps and both networkPerformance strings.
5. Cause 3: replay the same step plus ec2-catalog-describe-instance-types-m6a-p5 step task#13; compare ebsInfo.attachmentLimitType and ebsInfo.maximumEbsAttachments on the metal types.
6. Cause 4 and 5: replay ec2-catalog-describe-instance-types-c9gd-m5zn step task#26; compare networkInfo.networkCards[*].maximumNetworkInterfaces / defaultEnaQueueCountPerInterface, networkInfo.maximumNetworkInterfaces and processorInfo.sustainedClockSpeedInGhz.
7. Cause 6: replay ec2-catalog-describe-instance-types-m6a-p5 step task#9; compare the m7g.* capability flags and ebsInfo.ebsOptimizedInfo block.
