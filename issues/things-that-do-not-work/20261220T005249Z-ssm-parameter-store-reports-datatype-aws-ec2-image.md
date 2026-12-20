Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids ssm-public-ami-parameter-resolves-to-a-describable-amazon-image ssm-public-parameter-ami-lookup-and-errors ssm-windows-and-ecs-optimized-ami-parameters-resolve-to-image-metadata ssm-catalog-get-parameters-by-path ssm-catalog-get-parameters-by-path-os-images
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|GetParameter|2xx->2xx|$.Parameter.DataType
Issue-Key: ssm|GetParameters|2xx->2xx|$.Parameters[*].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.1-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.1-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.12-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.12-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.18-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.18-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-minimal-kernel-6.1-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-minimal-kernel-6.1-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-minimal-kernel-6.12-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-minimal-kernel-6.12-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-minimal-kernel-6.18-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-minimal-kernel-6.18-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-minimal-kernel-default-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-minimal-kernel-default-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2027-preview-ami-kernel-default-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2027-preview-ami-kernel-default-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2027-preview-ami-minimal-kernel-default-arm64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2027-preview-ami-minimal-kernel-default-x86_64"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn-ami-hvm-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn-ami-hvm-x86_64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn-ami-hvm-x86_64-s3"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn-ami-minimal-hvm-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn-ami-minimal-hvm-x86_64-s3"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn-ami-minimal-pv-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn-ami-minimal-pv-x86_64-s3"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn-ami-pv-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn-ami-pv-x86_64-s3"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-arm64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-4.14-hvm-arm64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-4.14-hvm-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-4.14-hvm-x86_64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-5.10-hvm-arm64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-5.10-hvm-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-5.10-hvm-x86_64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-default-hvm-arm64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-default-hvm-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-default-hvm-x86_64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-minimal-hvm-arm64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-minimal-hvm-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-minimal-kernel-4.14-hvm-arm64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-minimal-kernel-4.14-hvm-x86_64-ebs"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-minimal-kernel-5.10-hvm-arm64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-minimal-kernel-5.10-hvm-x86_64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-minimal-kernel-default-hvm-arm64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-amazon-linux-latest/amzn2-ami-minimal-kernel-default-hvm-x86_64-gp2"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/bottlerocket/aws-ecs-2/x86_64/latest/image_id"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ecs/optimized-ami/amazon-linux-2023/arm64/recommended/image_id"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ecs/optimized-ami/amazon-linux-2023/gpu/recommended/image_id"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/eks/optimized-ami/1.34/amazon-linux-2023/x86_64/standard/recommended/image_id"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/eks/optimized-ami/1.34/amazon-linux-2023/arm64/standard/recommended/image_id"].DataType
Issue-Related: 20261219T095403Z-ssm-aws-managed-catalogs-served-by-the-emulator.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: d44720c5af9d9a4ee9f206949266519725e3c676

# ssm Parameter Store reports DataType aws:ec2:image for AWS-published AMI parameters AWS records as text

> _Note: this issue was identified against the code base at commit `d44720c5af9d9a4ee9f206949266519725e3c676`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParameter

## Description
SHARED FAULT: every read path into the AWS-published /aws/service public-parameter tree (GetParameter, GetParameters, GetParametersByPath) stamps the returned Parameter.DataType with the image data type 'aws:ec2:image', while the recorded AWS responses for those same parameter names carry DataType 'text'. All of these are 200 responses whose body contents differ in exactly that member. 10 causes, one per diverging read.

Related open issue: 20261219T095403Z-ssm-aws-managed-catalogs-served-by-the-emulator.md ("ssm: AWS-managed catalogs served by the emulator diverge from the recorded AWS catalogs") describes this member as diverging in the OPPOSITE direction (it claims AWS reports 'aws:ec2:image' and the emulator 'text'). The recorded corpus replayed here shows the reverse on every affected step, and that issue's replay pointer names fixtures without step bindings, so none of the steps below are re-replayed by it. They are filed here with the exact fixture#step bindings.

Cause 1 of 10: GetParameter on an AMI public parameter.
AWS: 200; the Parameter body for an /aws/service/... AMI parameter carries DataType 'text'. Smithy: GetParameter -> Parameter.DataType -> ParameterDataType @length 0..128, documented as "The data type of the parameter, such as text, aws:ec2:image, or json. The default is text." Recorded behavior: AWS publishes these rows with DataType 'text'.
Emulator: the same read returns DataType 'aws:ec2:image'.
Why: a client that branches on DataType (for example, only resolving/validating a parameter whose DataType is an image type, or round-tripping DataType back into PutParameter) takes the wrong branch and may re-register the parameter under a data type AWS never assigned, which AWS then validates against a real AMI id.
Fix: the GetParameter handler's serialization of the public-parameter catalog rows (the seeded /aws/service parameter state must carry the data type the catalog records, not a type inferred from the parameter name or value shape).
Traces: ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids#task#3 (cluster also covers ssm-public-ami-parameter-resolves-to-a-describable-amazon-image#task#1 and #task#3, ssm-public-parameter-ami-lookup-and-errors#task#1 and #task#2, ssm-windows-and-ecs-optimized-ami-parameters-resolve-to-image-metadata#task#1 and #task#3).

Cause 2 of 10: GetParameters (batch form) on AMI public parameters.
AWS: 200; every Parameters[] entry carries DataType 'text'.
Emulator: $.Parameters[0].DataType and $.Parameters[1].DataType are both 'aws:ec2:image'.
Why: same as cause 1, for the batch read.
Fix: the GetParameters handler / shared parameter serializer.
Traces: ssm-public-parameter-ami-lookup-and-errors#task#3.

Cause 3 of 10: GetParametersByPath over /aws/service/ami-amazon-linux-latest.
AWS: 200; every al2023-/amzn2-/amzn-ami-* row carries DataType 'text'.
Emulator: every one of those rows carries DataType 'aws:ec2:image'. The same response additionally diverges on whole-row keys for the al2027-preview-ami-* names (the related issue above records those as rows the emulator invents and AWS does not publish).
Why: a path walk used to enumerate the AMI catalog mis-types every row at once.
Fix: the GetParametersByPath handler / the seeded public-parameter state.
Traces: ssm-catalog-get-parameters-by-path#task#1.

Cause 4 of 10: GetParametersByPath over /aws/service/ecs/optimized-ami/amazon-linux-2023/recommended.
AWS: 200 with .../recommended/image_id DataType 'text'.
Emulator: 'aws:ec2:image'.
Why: same as cause 3.
Fix: same component.
Traces: ssm-catalog-get-parameters-by-path#task#2.

Cause 5 of 10: GetParametersByPath over /aws/service/bottlerocket/aws-ecs-2/x86_64/latest.
AWS: 200 with .../latest/image_id DataType 'text'.
Emulator: 'aws:ec2:image'.
Why: same as cause 3.
Fix: same component.
Traces: ssm-catalog-get-parameters-by-path#task#3.

Cause 6 of 10: GetParametersByPath over /aws/service/ecs/optimized-ami/amazon-linux-2/recommended.
AWS: 200, image_id DataType 'text'. Emulator: 'aws:ec2:image'.
Why / Fix: as cause 3.
Traces: ssm-catalog-get-parameters-by-path-os-images#task#5.

Cause 7 of 10: GetParametersByPath over /aws/service/ecs/optimized-ami/amazon-linux-2023/arm64/recommended.
AWS: 200, image_id DataType 'text'. Emulator: 'aws:ec2:image'.
Why / Fix: as cause 3.
Traces: ssm-catalog-get-parameters-by-path-os-images#task#6.

Cause 8 of 10: GetParametersByPath over /aws/service/ecs/optimized-ami/amazon-linux-2023/gpu/recommended.
AWS: 200, image_id DataType 'text'. Emulator: 'aws:ec2:image'.
Why / Fix: as cause 3.
Traces: ssm-catalog-get-parameters-by-path-os-images#task#7.

Cause 9 of 10: GetParametersByPath over /aws/service/eks/optimized-ami/1.34/amazon-linux-2023/x86_64/standard/recommended.
AWS: 200, image_id DataType 'text'. Emulator: 'aws:ec2:image'.
Why / Fix: as cause 3.
Traces: ssm-catalog-get-parameters-by-path-os-images#task#8.

Cause 10 of 10: GetParametersByPath over /aws/service/eks/optimized-ami/1.34/amazon-linux-2023/arm64/standard/recommended.
AWS: 200, image_id DataType 'text'. Emulator: 'aws:ec2:image'.
Why / Fix: as cause 3.
Traces: ssm-catalog-get-parameters-by-path-os-images#task#9.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator (trace set simparity-wire-aws-v1, 2874 steps, 178 mismatched).

Cause 1 - ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids#task#3, GetParameter, expected status 200 / actual 200:
  $.Parameter.DataType: value_mismatch (expected 'text', got 'aws:ec2:image')
  cluster affects 7 steps across 4 fixtures.

Cause 2 - ssm-public-parameter-ami-lookup-and-errors#task#3, GetParameters, 200/200:
  $.Parameters[0].DataType: value_mismatch (expected 'text', got 'aws:ec2:image')
  $.Parameters[1].DataType: value_mismatch (expected 'text', got 'aws:ec2:image')

Cause 3 - ssm-catalog-get-parameters-by-path#task#1, GetParametersByPath, 200/200:
  $.Parameters[Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.1-arm64"].DataType: value_mismatch (expected 'text', got 'aws:ec2:image')
  ... same mismatch on every al2023-/amzn2-/amzn- row in the page, plus whole-row divergence keys for the al2027-preview-ami-* names.

Causes 4-10 - one GetParametersByPath step each, all 200/200, all the identical single mismatch:
  ssm-catalog-get-parameters-by-path#task#2: $.Parameters[Name="/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id"].DataType (expected 'text', got 'aws:ec2:image')
  ssm-catalog-get-parameters-by-path#task#3: .../bottlerocket/aws-ecs-2/x86_64/latest/image_id
  ssm-catalog-get-parameters-by-path-os-images#task#5: .../ecs/optimized-ami/amazon-linux-2/recommended/image_id
  ssm-catalog-get-parameters-by-path-os-images#task#6: .../ecs/optimized-ami/amazon-linux-2023/arm64/recommended/image_id
  ssm-catalog-get-parameters-by-path-os-images#task#7: .../ecs/optimized-ami/amazon-linux-2023/gpu/recommended/image_id
  ssm-catalog-get-parameters-by-path-os-images#task#8: .../eks/optimized-ami/1.34/amazon-linux-2023/x86_64/standard/recommended/image_id
  ssm-catalog-get-parameters-by-path-os-images#task#9: .../eks/optimized-ami/1.34/amazon-linux-2023/arm64/standard/recommended/image_id

Expected (AWS, from the recording): DataType "text" on every one of those parameters.
Actual (emulator): DataType "aws:ec2:image".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids, step task#3: GetParameter with Name = an /aws/service AMI public parameter. Compare $.Parameter.DataType against the recorded 'text'.
3. Replay ssm-public-parameter-ami-lookup-and-errors step task#3 (GetParameters over two AMI parameter names) and check $.Parameters[*].DataType.
4. Replay ssm-catalog-get-parameters-by-path steps task#1..task#3 and ssm-catalog-get-parameters-by-path-os-images steps task#5..task#9 (GetParametersByPath over the ami-amazon-linux-latest, ecs/optimized-ami, eks/optimized-ami and bottlerocket paths) and check every row's DataType.
5. Each read returns DataType 'aws:ec2:image' where the recording has 'text'.
