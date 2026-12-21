Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn
Issue-Key: kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn|_run_job#21|EgressRefused|job_id = s3c.create_job(**request())["JobId"]
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: ceb496a8ed9368c75fc67b4177401f3cab9535f7

# REOPENS 20261216T221148Z-kms-s3-s3control-the-modeled-s3control-accountid-host.md: the s3control {AccountId}. host prefix is still unserved, so the KMS/S3 Batch Operations rekey check still never reaches the emulator (1 cause)

> _Note: this issue was identified against the code base at commit `ceb496a8ed9368c75fc67b4177401f3cab9535f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
REOPENS 20261216T221148Z-kms-s3-s3control-the-modeled-s3control-accountid-host.md: its fix left the call refused. This bundle has 1 cause; it must be closed. (Several OPEN issues describe the same front door under other service tokens — e.g. 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md, 20261216T221148Z-s3control-reopens-the-modeled-s3control-accountid-host-prefix-is.md, 20261218T095919Z-s3control-reopens-s3control-s-modeled-accountid-host-prefix-is.md — none of them carries this check's replay key, so none covers it.)

Cause 1 of 1: the account-id-prefixed s3control authority the API model mandates is still not served, so every account-scoped s3control call this cross-service rekey check makes dies before any HTTP request is sent. Failing check id: kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820): CreateJob is POST /v20180820/jobs with @endpoint(hostPrefix: "{AccountId}."), and AccountId is bound BOTH as @httpHeader("x-amz-account-id") and as @hostLabel with pattern ^\d{12}$ (required). DescribeJob, UpdateJobStatus and ListJobs on the same Batch Operations path carry the same host prefix. An AWS SDK therefore prepends the request's 12-digit AccountId and a dot to the resolved endpoint authority — against real AWS <account-id>.s3-control.<region>.amazonaws.com, against a custom endpoint authority <account-id>.<that authority> — and AWS answers there with the operation's modeled 200 body (CreateJob -> JobId, @length 5-36, pattern ^[a-zA-Z0-9\-\_]+$) or one of its modeled refusals (BadRequestException/IdempotencyException/TooManyRequestsException, 400; InternalServiceException, 500). The '<12-digit account id>.' label is fixed only in POSITION; its value comes from the request's AccountId member, and the authority is whatever the client is pointed at.

Emulator: the emulator still announces and serves only the bare authority it is reached on. As soon as the SDK applies the modeled host prefix the address is refused before any request is made: 'CapabilityNotOffered: the target serves no address for <account-id>.<endpoint-host>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<endpoint-host>' is not the endpoint under test (<endpoint-host>); an emulator run may reach only the emulator". No HTTP status, no error code and no body is produced. (The account id and loopback authority seen in this run are per-environment values; the requirement is that <AccountId>.<served authority> is served and routed, not those literals.)

Why: no client can run S3 Batch Operations against the emulator at all — CreateJob/DescribeJob/UpdateJobStatus/ListJobs fail at address resolution instead of returning a response — so the whole KMS/S3/S3-Control workflow is unusable and the behaviors under test are unreachable: that an S3UpdateObjectEncryption job rekeys exactly the manifest-listed objects to the target key ARN and leaves unlisted objects on their original key, that a job whose target key is given as an ALIAS ARN (arn:<partition>:kms:<region>:<account-id>:alias/<name>) is refused, and that a job created with ConfirmationRequired rests Suspended until cancelled and then runs no tasks.

Fix: the emulator's HTTP front door — the set of authorities it announces it serves and its host-based dispatch — must accept and route the modeled '{AccountId}.' host prefix for the s3control endpoint, validate that label against the x-amz-account-id header and the ^\d{12}$ @hostLabel pattern, and land such requests on the same s3control Batch Operations handlers a bare-authority request reaches. Only then can CreateJob's KMS key-ARN validation and job settlement be exercised.

Traces: kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn, refused on its first account-scoped s3control call (CreateJob, from _run_job) with the pre-request EgressRefused.

## Evidence
Behavioral suite: 684/833 passed; kms__s3__s3control 0/1 (0%).

  #### [mismatch] kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(
    File "egress.py", line 317, in refuse -> raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Expected: botocore resolves the s3control host as '<AccountId>.' + the endpoint authority (CreateJob carries endpoint.hostPrefix "{AccountId}."; AccountId is @hostLabel, pattern ^\d{12}$); that host answers; CreateJob returns a JobId; DescribeJob settles the job to 'Complete' with ProgressSummary (total, succeeded, failed) = (2, 2, 0); the two manifest-listed objects read back with ServerSideEncryption 'aws:kms' and SSEKMSKeyId = the target key ARN while the unlisted object keeps the first key; a CreateJob whose SSEKMS.KMSKeyArn is an ALIAS ARN is refused ('InvalidRequest', 'Request invalid'); and a job naming a key ARN in another Region with ConfirmationRequired=true rests Suspended with no FailureReasons until UpdateJobStatus cancels it with (succeeded, failed) = (0, 0).

Actual: nothing is served on the host-prefixed address, so the call fails at address resolution — no HTTP status, no error code, no body. The account id (000000000000) and the authority (127.0.0.1) in the message are per-run values, not requirements.

Prior issue 20261216T221148Z-kms-s3-s3control-the-modeled-s3control-accountid-host.md is recorded as FIXED for exactly this check id, yet the identical pre-request refusal reproduces on this commit.

## Steps to Reproduce
1. Clone the repo and boot the emulator; confirm s3control answers on the BARE authority (e.g. POST /v20180820/jobs with header x-amz-account-id: <12-digit account id>).
2. With boto3, create an s3control client against the emulator endpoint and call s3control.create_job(AccountId=<account id>, Operation={'S3UpdateObjectEncryption': {'ObjectEncryption': {'SSEKMS': {'KMSKeyArn': <key arn>}}}}, ...), then describe_job/list_jobs/update_job_status.
3. Observe botocore applying @endpoint(hostPrefix "{AccountId}.") and addressing '<account id>.<emulator authority>'; the request never reaches the emulator — under the harness it is refused with 'CapabilityNotOffered: the target serves no address for <account id>.<authority>' / simparity.egress.EgressRefused.
4. Fix the front door: accept and route '<12-digit account id>.<served authority>' to the same s3control handlers, validating the host label against the x-amz-account-id header and the ^\d{12}$ pattern.
5. Then verify the behavior under test: the encryption-update job rekeys exactly the manifest-listed objects and leaves the unlisted one alone, an alias ARN target key is refused InvalidRequest/'Request invalid', and a ConfirmationRequired job rests Suspended and runs no tasks when cancelled.
6. Re-replay kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn.
