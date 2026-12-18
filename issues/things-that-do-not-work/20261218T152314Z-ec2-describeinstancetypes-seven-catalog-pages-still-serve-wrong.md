Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c1-c9g
Issue-Step: task#30
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c1-c9g ec2-catalog-describe-instance-types-c9gd-m5zn ec2-catalog-describe-instance-types-m6a-p5 ec2-catalog-describe-instance-types-r8idb-z1d
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.metal-96xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.metal-96xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i8g.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="p5.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="p5.4xlarge"].supportedUsageClasses.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="vt1.24xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="vt1.3xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="vt1.3xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Related: 20261203T223512Z-ec2-describeinstancetypes-omits-gpuinfo-and-derives-accelerator-family.md
Issue-Related: 20261208T104503Z-ec2-instance-type-catalog-rows-carry-computed-hardware.md
Issue-Related: 20261208T191746Z-ec2-describeinstancetypes-c8in-g6e-m7i-rows-derive-validcores.md
Issue-Related: 20261213T145534Z-ec2-describeinstancetypes-catalog-collapses-validcores-and-serves-wrong-hardware.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 663a23f6f1872870c123c53f1c11686772673f0d

# ec2 DescribeInstanceTypes: seven catalog pages still serve wrong vCPU, network-card and EBS values

> _Note: this issue was identified against the code base at commit `663a23f6f1872870c123c53f1c11686772673f0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
7 causes. DescribeInstanceTypes answers 200 with a well-formed body in every one of these clusters, but the catalog ROWS it serves are derived/synthesized rather than taken from the real instance-type catalog: vCpuInfo.validCores is emitted as a running 1..N count (or collapsed to a single scalar) instead of the type's real core steps, per-network-card attributes (maximumNetworkInterfaces, defaultEnaQueueCountPerInterface, maximumEnaQueueCount, baseline/peak bandwidth, networkPerformance) are computed from the type name, ebsInfo.attachmentLimitType/maximumEbsAttachments are wrong for metal types, and supportedUsageClasses omits capacity-block. Smithy (services/service-com-amazonaws-ec2-amazonec2): InstanceTypeInfo.VCpuInfo.ValidCores is a list of integers, NetworkInfo.MaximumNetworkInterfaces and NetworkCardInfo.MaximumNetworkInterfaces/MaximumEnaQueueCount are integers, EbsInfo.AttachmentLimitType is an enum ('dedicated'|'shared'), SupportedUsageClasses is a list; the per-type VALUES are not modelled, so each cause below is 'recorded behavior only' and quotes what the recording returns. The HTTP status (200) and the element names match everywhere; only the values diverge. Open issues on this operation that do NOT cover these clusters (none carries their replay key): 20261218T014115Z-ec2-describeinstancetypes-instance-type-catalog-data-diverges-from.md, 20261214T092347Z-ec2-describeinstancetypes-validcores-enumeration-and-per-card-ena.md, 20261202T035921Z-ec2-describeinstancetypes-catalog-rows-diverge-per-instance-family-absent.md, 20261203T142704Z-ec2-describeinstancetypes-m6i-r4-page-rows-are-synthesized.md, 20261207T145149Z-ec2-describeinstancetypes-serves-wrong-instance-type-catalog-attributes.md, 20261215T063246Z-ec2-r6id-r8idb-r8idn-m8gn-m9gd-catalog-rows.md, 20261216T053217Z-ec2-describeinstancetypes-i7ie-i8ge-im4gn-m5zn-m6i-r6in.md. Note for the fixer: this replay also reports ~38 further DescribeInstanceTypes clusters in the same catalog-fixture family with no owning issue; fixing the catalog source rather than the seven rows below is what closes them.

Cause 1 of 7: the c8id rows (fixture ec2-catalog-describe-instance-types-c1-c9g, step task#30).
  AWS: recorded behavior only. For c8id.24xlarge the recording returns networkInfo.maximumNetworkInterfaces = 16 and the same value under networkInfo.networkCards.item.maximumNetworkInterfaces, and vCpuInfo.validCores enumerating the type's real core steps (4, 6, 8, 10, 12, 14, ... for the 24xlarge); the 32xlarge/48xlarge/96xlarge rows carry their own step sequences.
  Emulator: maximumNetworkInterfaces = 20 on both paths, and validCores emitted as 1, 2, 3, 4, 5, ... one entry per index.
  Why: a client that validates CpuOptions.CoreCount against validCores, or that sizes ENI budgets from maximumNetworkInterfaces, accepts core counts AWS refuses and plans against an interface limit that does not exist.
  Fix: the DescribeInstanceTypes catalog table and its vCpuInfo/networkInfo projection in the operation's handler.
  Traces: ec2-catalog-describe-instance-types-c1-c9g#task#30

Cause 2 of 7: the c8in rows (same fixture, step task#31).
  AWS: recorded behavior only. c8in.48xlarge validCores steps in threes (6, 9, 12, 15, 18, ...); c8in.8xlarge carries its own maximumNetworkInterfaces; c8in.96xlarge and c8in.metal-96xl are two-network-card types, each card reporting its own baselineBandwidthInGbps, peakBandwidthInGbps, networkPerformance and maximumEnaQueueCount; c8in.metal-48xl and c8in.metal-96xl report ebsInfo.attachmentLimitType 'dedicated' with their own maximumEbsAttachments.
  Emulator: validCores again 1, 2, 3, ...; the metal rows report attachmentLimitType 'shared' and a different maximumEbsAttachments; the per-card bandwidth/queue values differ from the recording on both cards.
  Why: multi-card types look single-card-shaped, so an EFA/ENA placement decision made from networkCards is wrong.
  Fix: same catalog table; the networkCards list must be per-card data, not one card repeated.
  Traces: ec2-catalog-describe-instance-types-c1-c9g#task#31

Cause 3 of 7: the c9g rows (same fixture, step task#33).
  AWS: recorded behavior only. c9g.48xlarge and c9g.16xlarge return validCores as a LIST of core steps (4, 6, 8, ... up to 192 and up to 64 respectively); c9g.metal-48xl returns ebsInfo.attachmentLimitType 'dedicated'; c9g.medium returns networkCards.item.baselineBandwidthInGbps 0.55.
  Emulator: validCores collapses to the single scalar top value ('192', '64') instead of a list (type_mismatch), attachmentLimitType is 'shared', and baselineBandwidthInGbps is 0.52.
  Why: validCores as a scalar breaks every SDK that deserializes it as a list, and the bandwidth value is simply a different number than AWS publishes.
  Fix: the serializer for vCpuInfo.validCores (must always emit the list) plus the catalog row values.
  Traces: ec2-catalog-describe-instance-types-c1-c9g#task#33

Cause 4 of 7: i8g metal EBS attachment limit (fixture ec2-catalog-describe-instance-types-c9gd-m5zn, step task#25).
  AWS: recorded behavior only; i8g.metal-48xl returns ebsInfo.attachmentLimitType 'dedicated'.
  Emulator: 'shared'.
  Why: a client deciding how many EBS volumes it may attach to a bare-metal instance reads the wrong limit model.
  Fix: the catalog's ebsInfo projection for metal sizes.
  Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#25

Cause 5 of 7: the p5 rows (fixture ec2-catalog-describe-instance-types-m6a-p5, step task#41).
  AWS: recorded behavior only. p5.48xlarge validCores steps in twelves (12, 24, 36, 48, 60, 72, 84, 96 — eight entries); p5.4xlarge returns networkCards.item.defaultEnaQueueCountPerInterface 16 and supportedUsageClasses ['capacity-block', 'on-demand', 'spot'].
  Emulator: validCores is 8, 12, 16, 20, 24, 28, 32, 64, 96 (nine entries, one extra); defaultEnaQueueCountPerInterface is 8; supportedUsageClasses is ['on-demand', 'spot'] — 'capacity-block' is absent.
  Why: capacity-block is how accelerated capacity is actually purchased, so a client filtering instance types by usage class never offers it.
  Fix: the catalog row for the p5 family (usage classes and ENA queue defaults) and the validCores generator.
  Traces: ec2-catalog-describe-instance-types-m6a-p5#task#41

Cause 6 of 7: the r9gd rows (fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#5).
  AWS: recorded behavior only; r9gd.metal-48xl returns ebsInfo.attachmentLimitType 'dedicated' and r9gd.medium returns networkCards.item.baselineBandwidthInGbps 0.55.
  Emulator: 'shared' and 0.52.
  Why: same class of wrong capacity data as causes 3 and 4, on another family.
  Fix: the catalog rows for the r9gd family.
  Traces: ec2-catalog-describe-instance-types-r8idb-z1d#task#5

Cause 7 of 7: the vt1 rows (same fixture, step task#24).
  AWS: recorded behavior only; vt1.3xlarge returns baselineBandwidthInGbps and peakBandwidthInGbps 3.125, and vt1.24xlarge's validCores ends at its real top core step (the third entry is 48).
  Emulator: the bandwidths are rounded to 3.12, and validCores continues past the end (third entry 18, then extra entries 24, 30, 36, 42, 48).
  Why: the bandwidth fields are published to three decimals and the emulator truncates them; the over-long validCores list offers core counts the type does not support.
  Fix: the catalog's bandwidth formatting (no rounding) and the validCores generator.
  Traces: ec2-catalog-describe-instance-types-r8idb-z1d#task#24

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 7 DescribeInstanceTypes mismatch clusters with no owning issue and no stub. Representative: fixture ec2-catalog-describe-instance-types-c1-c9g step task#30 — status 200 expected and 200 returned, but $.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.24xlarge"].networkInfo.maximumNetworkInterfaces expected '16', got '20'; the same under .networkInfo.networkCards.item.maximumNetworkInterfaces; and .vCpuInfo.validCores.item[0..n] expected '4','6','8','10','12','14','16','18','20','22',... got '1','2','3','4','5','6','7','8','9','10',.... The other six clusters are listed cause by cause in the description with their own fixture#step, covering c8in (task#31), c9g (task#33), i8g metal (c9gd-m5zn#task#25), p5 (m6a-p5#task#41), r9gd (r8idb-z1d#task#5) and vt1 (r8idb-z1d#task#24). Every divergence is a value under a 200 response; no status or error code is involved.

## Steps to Reproduce
1. Clone this checkout and boot the emulator. 2. Replay the wire corpus (replay_wire_corpus). 3. For cause 1, call DescribeInstanceTypes for the c8id page the fixture step ec2-catalog-describe-instance-types-c1-c9g#task#30 requests and compare instanceTypeSet.item[instanceType="c8id.24xlarge"].networkInfo.maximumNetworkInterfaces and .vCpuInfo.validCores against the recorded response. 4. Repeat per cause with the fixture#step named under Traces: each requests one catalog page and asserts that family's rows.
