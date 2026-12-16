Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__fsx.deploy-fsx-snapmirror-policy-missing-file-system-rejected
Issue-Key: cloudformation__fsx.deploy-fsx-snapmirror-policy-missing-file-system-rejected|run#10|AssertionError|assert re.fullmatch(r"fs-[0-9a-f]{17}", fs_id), f"file system Ref shape {fs_id!r}"
Issue-Finder-Service: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# cloudformation__fsx: Ref on an AWS::FSx::FileSystem resolves to a generated CloudFormation physical name instead of the FSx file-system id (fs-<17 hex>)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One root cause, net-new and distinct from the two already filed in 20261109T223435Z-cloudformation-fsx-2-net-new-causes-aws-fsx.md (unregistered AWS::FSx::DataRepositoryAssociation, and an invalid PerUnitStorageThroughput being accepted): here the stack is accepted and reaches CREATE_COMPLETE, but the resource's physical id is wrong.

Cause 1 of 1: the AWS::FSx::FileSystem resource handler assigns an auto-generated CloudFormation physical resource id rather than the FSx FileSystemId, so Ref returns a name no FSx API accepts.
AWS: for AWS::FSx::FileSystem the Ref intrinsic returns the file system's id — the FileSystemId that FSx CreateFileSystem returned, of the form `fs-` followed by 17 hexadecimal digits — and that value is usable directly as FileSystemId on FSx calls and as a property of dependent resources. Recorded behavior only for the exact id text (the AWS CloudFormation resource reference documents Ref as returning the file system id; the Smithy FSx model has no CloudFormation binding to cite).
Emulator: a stack with an ONTAP AWS::FSx::FileSystem reaches CREATE_COMPLETE, but the stack output `{"Ref": "Ontap"}` resolves to CloudFormation's default generated-name pattern `<stack-name>-<logical-id>-<random suffix>` (observed shape: a stack name, then the logical id `Ontap`, then a hex-ish suffix) instead of an `fs-<17 hex>` id. Hypothesis: the AWS::FSx::FileSystem handler is falling back to the generic physical-name generator because it never calls FSx CreateFileSystem / never records the returned FileSystemId as the resource's physical id.
Why: every downstream use of the file system breaks. A template that passes `{"Ref": "FileSystem"}` into a child resource's FileSystemId, or a client that reads the stack output and calls DescribeFileSystems/CreateBackup/CreateSnapmirrorPolicy with it, gets a value FSx cannot resolve (FileSystemNotFound) — and the stack itself claims to have created a file system that FSx does not hold under that id. The whole 'deploy a file system, then deploy resources on it' pattern is unusable, and dependent negative checks cannot even reach their subject.
Fix: the CloudFormation AWS::FSx::FileSystem resource handler — provision through the FSx CreateFileSystem path and set the resource's physical resource id (the value Ref resolves to) to the returned FileSystemId, so Ref yields `fs-<17 hex>` and GetAtt attributes resolve from the real file system. The generic name generator must not be the fallback for this type.
Traces: cloudformation__fsx.deploy-fsx-snapmirror-policy-missing-file-system-rejected.

## Evidence
Expected: the stack output built from {"Ref": "Ontap"} on an AWS::FSx::FileSystem matches `fs-[0-9a-f]{17}` and names a file system DescribeFileSystems resolves.
Actual: AssertionError: file system Ref shape 'sim2real-cfnsmp-fs-71d2287a0cfe-Ontap-4342CC9A0023' — i.e. <stack-name>-<logical id 'Ontap'>-<generated suffix>. The specific stack name and suffix are per-run values; the requirement is the `fs-` + 17 hex-digit FSx id shape and that the id resolves in FSx.
Check: cloudformation__fsx.deploy-fsx-snapmirror-policy-missing-file-system-rejected, assertion at check line 296 (`assert re.fullmatch(r"fs-[0-9a-f]{17}", fs_id)`), reached after the stack ended CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. CreateStack with a template containing an AWS::EC2::VPC, an AWS::EC2::Subnet in it, and an AWS::FSx::FileSystem (FileSystemType ONTAP, StorageCapacity 1024, SubnetIds [{Ref: Subnet}], OntapConfiguration {DeploymentType SINGLE_AZ_1, ThroughputCapacity 128, PreferredSubnetId {Ref: Subnet}}), with Outputs {OntapId: {Value: {Ref: <file-system logical id>}}}.
3. Wait for CREATE_COMPLETE, then read the OntapId output from DescribeStacks.
4. Observe it is a generated `<stack>-<logical-id>-<suffix>` name, not `fs-<17 hex>`.
5. Pass that value as FileSystemId to fsx.describe_file_systems — AWS resolves the Ref value, the emulator's does not.
