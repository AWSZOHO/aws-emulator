Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__s3control.deploy-access-grant-object-sub-prefix-without-prefix-type-rejected cloudformation__s3__s3control.deploy-access-grant-prefix-type-change-replaces-the-grant cloudformation__s3__s3control.deploy-access-grant-retag-alone-rejected-as-a-duplicate-grant
Issue-Key: cloudformation__s3__s3control.deploy-access-grant-object-sub-prefix-without-prefix-type-rejected|<lambda>#5|EgressRefused|expect_error(lambda: s3c.get_access_grants_instance(AccountId=account), *_NO_INSTANCE)
Issue-Key: cloudformation__s3__s3control.deploy-access-grant-prefix-type-change-replaces-the-grant|<lambda>#5|EgressRefused|expect_error(lambda: s3c.get_access_grants_instance(AccountId=ctx.account), *_NO_INSTANCE)
Issue-Key: cloudformation__s3__s3control.deploy-access-grant-retag-alone-rejected-as-a-duplicate-grant|<lambda>#5|EgressRefused|expect_error(lambda: s3c.get_access_grants_instance(AccountId=ctx.account), *_NO_INSTANCE)
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# cloudformation__s3__s3control: the modeled s3control {AccountId}. host prefix is unserved, so three CFN Access Grants deploy checks never reach s3control (1 cause)

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessGrantsInstance

## Description
This bundle has 1 cause; it must be closed. NOTE: the open issue 20261127T121521Z-cloudformation-s3-s3control-s3control-accountid-host-prefix-unserved.md describes the same front-door defect under this service token but does NOT carry the replay keys of these three checks, so they are not covered by it and are filed here; fixing that issue's front door should close this one, and these three check ids must be re-replayed to confirm.

Cause 1 of 1: the emulator announces/serves no address for the account-id-prefixed s3control host that the API model mandates, so the s3control verification calls these three CloudFormation Access Grants deploy checks make are never delivered. Failing check ids: cloudformation__s3__s3control.deploy-access-grant-object-sub-prefix-without-prefix-type-rejected, cloudformation__s3__s3control.deploy-access-grant-prefix-type-change-replaces-the-grant, cloudformation__s3__s3control.deploy-access-grant-retag-alone-rejected-as-a-duplicate-grant.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml, endpointPrefix 's3-control', sigv4Name 's3'): every account-scoped s3control operation carries @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as BOTH @httpHeader("x-amz-account-id") and @hostLabel, target AccountId with pattern ^\d{12}$. Verified on the Access Grants operations these checks drive, e.g. GetAccessGrant (GET /v20180820/accessgrantsinstance/grant/{AccessGrantId}, endpoint.hostPrefix "{AccountId}."). An AWS SDK therefore prepends the request's 12-digit AccountId and a dot to the resolved endpoint authority: against real AWS the request goes to <account-id>.s3-control.<region>.amazonaws.com, and against a custom endpoint authority to <account-id>.<that authority>, where AWS answers the operation's modeled 200 body or its modeled refusal. The '<12-digit account id>.' segment is fixed only in its POSITION; its value comes from the request's AccountId member.

Emulator: the emulator offers only the bare endpoint authority it is reached on. When the SDK applies the modeled host prefix, the address is refused before any HTTP request is made: 'CapabilityNotOffered: the target serves no address for <account-id>.<endpoint-host>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<endpoint-host>' is not the endpoint under test (<endpoint-host>); an emulator run may reach only the emulator". No HTTP status, no error code and no body is produced. (In this run the host was 000000000000.127.0.0.1; the account id and the loopback authority are per-environment values — the requirement is that <AccountId>.<served authority> is served and routed, not those literals.)

Why: a client that deploys AWS::S3::AccessGrant / AWS::S3::AccessGrantsInstance / AWS::S3::AccessGrantsLocation through CloudFormation and then verifies the result with the s3control API cannot verify anything: the s3control leg of every such workflow fails at address resolution instead of returning a response. The three behaviors under test are therefore unreachable — that an object-level grant naming a sub-prefix without the matching S3PrefixType is refused; that changing the grant's S3PrefixType is a REPLACEMENT update (old grant deleted, new grant id issued); and that a tags-only update to an otherwise identical grant is refused as a duplicate grant rather than accepted.

Fix: the emulator's HTTP front door — the set of authorities it announces it serves and its host-based request dispatch — must accept and route the modeled '{AccountId}.' host prefix for the s3control endpoint, validate the label against the x-amz-account-id header and the AccountId @hostLabel pattern ^\d{12}$, and land such requests on the same s3control Access Grants handlers a bare-authority request reaches. Only then can the CloudFormation AWS::S3::AccessGrant* resource handlers' create/update/replace and duplicate-grant semantics be exercised.

Traces: the three failing check ids above; all three report the identical pre-request EgressRefused on <account-id>.<endpoint-host>.

## Evidence
Behavioral suite: 1/88 passed (1.1%); cloudformation__s3__s3control 0/12. The three checks under this heading that are not marked OWNED report the same pre-request failure:

  #### [mismatch] cloudformation__s3__s3control.deploy-access-grant-object-sub-prefix-without-prefix-type-rejected
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(
    File "egress.py", line 317, in refuse -> raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

  #### [mismatch] cloudformation__s3__s3control.deploy-access-grant-prefix-type-change-replaces-the-grant   (identical EgressRefused)
  #### [mismatch] cloudformation__s3__s3control.deploy-access-grant-retag-alone-rejected-as-a-duplicate-grant (identical EgressRefused)

Expected: botocore resolves the s3control host as '<AccountId>.' + the endpoint authority (every account-scoped s3control operation carries endpoint.hostPrefix "{AccountId}."; AccountId is @hostLabel with pattern ^\d{12}$) and that host answers the operation's modeled 200 body or its modeled refusal, so each check can read the deployed grant back.

Actual: nothing is served on the host-prefixed address, so the call fails at address resolution — no HTTP status, no error code, no body. The account id (000000000000) and the authority (127.0.0.1) in the message are per-run values.

These three check ids do not appear in the Issue-Trace-Ids / Issue-Key lines of 20261127T121521Z-cloudformation-s3-s3control-s3control-accountid-host-prefix-unserved.md, which is why the replay reports them as unowned.

## Steps to Reproduce
1. Clone the repo and boot the emulator; confirm the s3control endpoint answers on the BARE authority (e.g. GET /v20180820/accessgrantsinstance with header x-amz-account-id: <12-digit account id>).
2. With boto3, create an s3control client against the emulator's endpoint and call any account-scoped Access Grants operation, e.g. s3control.get_access_grants_instance(AccountId=<account id>) or s3control.get_access_grant(AccountId=<account id>, AccessGrantId=<id>).
3. Observe that botocore applies the modeled @endpoint(hostPrefix "{AccountId}.") and addresses '<account id>.<emulator authority>'; the request never reaches the emulator — under the harness it is refused with 'CapabilityNotOffered: the target serves no address for <account id>.<authority>' and simparity.egress.EgressRefused.
4. Fix the front door: accept and route '<12-digit account id>.<served authority>' to the same s3control handlers, validating the host label against the x-amz-account-id header and the ^\d{12}$ pattern.
5. Then deploy the three CloudFormation templates and verify: an AWS::S3::AccessGrant naming an object-level sub-prefix without the matching S3PrefixType is refused; changing S3PrefixType replaces the grant (new AccessGrantId, old one gone); a tags-only update to an otherwise identical grant is refused as a duplicate grant.
6. Re-replay the three check ids listed in trace_ids.
