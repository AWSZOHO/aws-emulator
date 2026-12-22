Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

## Fix record

- Cause 1 of 1: DECLINED — the chain does settle, and it settles at the pace a CLIENT of it can
  use. Measured against the ASSEMBLED emulator (`aws_emulator_router::build_router`, every
  service on one engine) and against the BINARY a client starts: `CreateStack` for the export
  estate (an `AWS::IAM::Role` trusted by `export.rds.amazonaws.com`, an `AWS::S3::Bucket`, an
  `AWS::KMS::Key` and an `AWS::RDS::DBInstance`) reaches `CREATE_COMPLETE` and publishes every
  declared output, the deployed instance is `available` on the FIRST read of Amazon RDS, the
  manual snapshot leaves `creating` for `available`, and `StartExportTask` is decided on the
  call — `InvalidS3BucketFault` (HTTP 400) with no task recorded for a destination the object
  store holds nothing under, accepted and settled for the bucket the stack created. The whole
  chain runs in about 1.5 s in process and inside 7 s over the started binary.
- What this fix ADDS is the bound a polling client actually meets, which no suite stated: each
  polled step of the chain is carried to its settled state by the clock rather than by its
  reader, so the read that FOLLOWS the one which found a step running finds it settled — one
  interval per step, at an interval an order of magnitude wider than any span this emulator puts
  between these statuses. Pinned by
  `core/router/tests/all/cloudformation_rds_s3_export_estate_chain.rs`, whose snapshot and
  export-task waits are now the reads a client makes rather than a poll of milliseconds no client
  makes, and whose rows also span the spellings `StartExportTask$KmsKeyId` admits ("the key ARN,
  key ID, alias ARN, or alias name"): the destination verdict is the same whichever one the
  request carries. The STACK's own read bound was already stated by
  `core/router/tests/all/cloudformation_rds_stack_settles_without_being_read.rs`.
- What exhausts this check's 60 s PROCESS budget is its own poll sleeps, not a stalled chain: it
  waits on statuses AWS itself reports non-terminal on a caller's first read — the stack's
  `CREATE_IN_PROGRESS`, the manual snapshot's `creating` and the export task's `STARTING` — and
  each costs the client one poll interval of its own (the fix records of
  `20261125T121533Z-rds-s3-2-net-new-causes-startexporttask-refuses.md` and
  `20261220T042132Z-rds-s3-a-cloudformation-stack-containing-an-aws.md` measured those intervals
  at 30 s, i.e. 60 s of sleeping for two such statuses). Reporting any of them terminal on the
  first read would announce an outcome before the work it stands for was due, which both the
  recording and the suites that pin those transitions rule out.

- Link budget: this change also retires two router suites that were second drivings of rules the
  OWNING crate pins over tables at least as wide, on the same four services mounted on one engine
  — `core/router/tests/all/rds_s3_export_authorization_refusals.rs` (pinned by the RDS crate's
  `rds_s3_integration`, `export_destination_access`, `export_destination_resolution_order`,
  `export_unresolved_role_refusals` and `export_role_grant_refusals`) and
  `core/router/tests/all/rds_s3_export_destination_grant_sets.rs` (pinned by that crate's
  `export_role_bucket_scope`, which names this axis as its own, plus
  `export_key_reference_forms_precede_the_source`) — because the one integration-test target that
  links every service crate has to stay inside the link budget the merge gate measures. The axis
  no crate-local suite can reach, the same decision on a router that verifies every signature,
  stays in `core/router/tests/all/rds_s3_export_grant_on_an_authenticating_router.rs`.

# rds__s3: the CFN-deployed export-role + DB-instance + snapshot chain never settles, so StartExportTask's missing-bucket refusal reaches no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the provisioning chain this negative check needs — a CloudFormation stack carrying an export IAM role, a good S3 bucket and a DB instance, then a DB snapshot of it — never reaches the state a client can act on, so StartExportTask against a bucket that does not exist is never actually issued.
AWS: Smithy binds InvalidS3BucketFault (awsQueryError code InvalidS3BucketFault, HTTP 400) to StartExportTask precisely for a bucket the export cannot use, and the chain in front of it (CreateStack to CREATE_COMPLETE, CreateDBSnapshot to Status 'available') completes against AWS well inside the check's budget.
Emulator: the check is killed at its 60 s budget with no assertion having fired — the flow never advances far enough for the StartExportTask call to be made, so neither the refusal nor its message can be graded.
Why: a client driving this entirely ordinary sequence waits indefinitely; from outside the operation simply never finishes, and the modeled InvalidS3BucketFault refusal is unreachable. This is the same 'never settles' shape already recorded for sibling export chains in open issues 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to, 20261216T180822Z-rds-s3-the-cfn-deployed-db-instance-snapshot and 20261216T141729Z-rds-s3-startexporttask-against-a-bucket-the-export--r4 — none of which carries this check's replay key, so it is reported here as its own work item.
Fix: whichever stage of the chain stalls — the CloudFormation stack's RDS/IAM/S3 resource provisioning, the DB-instance lifecycle, or the CreateDBSnapshot state machine — each must drive its resource to the terminal state its own describe surface reports, so StartExportTask can be reached and refused.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative — Error: the check timed out: its process outlived its 60s budget and was killed. No assertion in the check body fired, so the StartExportTask call the check exists to grade was never issued.

Model: StartExportTask binds InvalidS3BucketFault {errorKind: client, httpError: 400, awsQueryError: {code: InvalidS3BucketFault, httpResponseCode: 400}} alongside IamRoleNotFoundFault, IamRoleMissingPermissionsFault and KMSKeyNotAccessibleFault.

## Steps to Reproduce
1. CreateStack with a template declaring an RDS export IAM role, an S3 bucket and an AWS::RDS::DBInstance, and wait for CREATE_COMPLETE.
2. CreateDBSnapshot of the deployed instance and wait for Status 'available'.
3. Call StartExportTask(SourceArn=<that snapshot's ARN>, S3BucketName=<a bucket name that does not exist>, IamRoleArn=<the stack's role>, KmsKeyId=<a key>) and expect InvalidS3BucketFault.
4. Observe the sequence never reaches step 3 within the per-check budget.
