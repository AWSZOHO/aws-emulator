Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3control.deploy-s3-access-grants-instance-location-grant-lifecycle
Issue-Key: cloudformation__s3control.deploy-s3-access-grants-instance-location-grant-lifecycle|run#8|EgressRefused|prior = s3c.get_access_grants_instance(AccountId=account)
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 463efd2bd0c6e5178c289af27f6eb5bb6819360a

# cloudformation__s3control: the modeled s3control {AccountId}. host prefix is unserved, so the CFN Access Grants instance/location/grant lifecycle check never reaches s3control (1 cause)

> _Note: this issue was identified against the code base at commit `463efd2bd0c6e5178c289af27f6eb5bb6819360a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessGrantsInstance

## Description
The CloudFormation + S3 Control Access Grants lifecycle check dies on its very first s3control call, before any stack is created. This bundle has 1 cause; it must be closed.

Cause 1 of 1: the emulator announces/serves only the bare endpoint authority, so the account-id-prefixed s3control host the API model mandates resolves to nothing and no s3control request is ever delivered.
Failing checks for this cause: cloudformation__s3control.deploy-s3-access-grants-instance-location-grant-lifecycle.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml). Every account-scoped S3 Control operation this check uses carries @endpoint(hostPrefix: "{AccountId}.") with AccountId bound as @httpHeader("x-amz-account-id") + @hostLabel, required, pattern ^\d{12}$: GetAccessGrantsInstance (GET /v20180820/accessgrantsinstance, 200), GetAccessGrantsLocation (GET /v20180820/accessgrantsinstance/location/{AccessGrantsLocationId}, 200), GetAccessGrant (GET /v20180820/accessgrantsinstance/grant/{AccessGrantId}, 200), ListAccessGrants and ListAccessGrantsLocations. An SDK therefore addresses '<12-digit account id>.' + the endpoint authority (real AWS: <account-id>.s3-control.<region>.amazonaws.com) and AWS answers there; the prefixing is fixed by the model, the account id is a request value. The refusals this check grades are recorded behavior only (the model declares no errors on these operations): GetAccessGrantsInstance with no instance in the account answers Code='AccessGrantsInstanceNotExistsError', Message='Access Grants Instance does not exist'; GetAccessGrant for a removed grant answers Code='NoSuchAccessGrantError', Message='The specified access grant does not exist'; GetAccessGrantsLocation for a removed location answers Code='NoSuchAccessGrantsLocationError', Message='The specified access grants location does not exist'. In each of those messages the whole text is fixed — there is no variable part.

Emulator: the modeled host is refused at address resolution, before any HTTP request is written: 'CapabilityNotOffered: the target serves no address for <account id>.<endpoint host>' / simparity.egress.EgressRefused: "egress refused: '<account id>.<endpoint host>' is not the endpoint under test (<endpoint host>); an emulator run may reach only the emulator." No HTTP status, no error code and no body are produced at all. (The account '000000000000' and host '127.0.0.1' in this run are per-environment values and are not part of the requirement.)

Why: a client that provisions Access Grants resources through CloudFormation and then verifies them at the owning service gets nothing. The check cannot even establish its precondition (that the account has no Access Grants instance yet, signalled by the AccessGrantsInstanceNotExistsError refusal), and it can never read back the instance ARN/id, list locations by LocationScope, list grants by GrantScope, read GetAccessGrantsLocation.LocationScope/IAMRoleArn or GetAccessGrant.Grantee/Permission/AccessGrantsLocationId/AccessGrantsLocationConfiguration/GrantScope, nor observe the post-delete NoSuchAccessGrantError / NoSuchAccessGrantsLocationError / AccessGrantsInstanceNotExistsError refusals. A deployed Access Grants instance is indistinguishable from one that was never created, and a stack delete is indistinguishable from a leak.

Fix: the emulator's HTTP front door — the set of authorities it announces it serves plus its host-based request dispatch — must accept and route the modeled '{AccountId}.' host prefix for the s3control endpoint onto the same s3control handlers that answer on the bare authority: parse the host label off, validate it against ^\d{12}$ and reconcile it with the x-amz-account-id header instead of treating it as an unknown vhost. Same root cause as the already-open issues 20261117T130148Z-cloudformation-s3control-the-s3control-accountid-host-prefix-is.md, 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md and 20261209T152102Z-s3control-access-grants-checks-never-reach-the-emulator.md, each of which carries only its own checks' replay keys and therefore does not cover this check. Note 20261109T211344Z-cloudformation-s3control-5-net-new-causes-three-aws.md covers unregistered AWS::S3::* resource types and stack-Outputs defects, not host-prefix reachability — this check fails before its stack is ever created.

Traces: cloudformation__s3control.deploy-s3-access-grants-instance-location-grant-lifecycle.

## Evidence
Behavioral suite: cloudformation__s3control 0/7, lambda__s3__s3control 0/1, s3control 0/39 — this is the only check under cloudformation__s3control that no open issue owns. It reports:

  [mismatch] cloudformation__s3control.deploy-s3-access-grants-instance-location-grant-lifecycle
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve / refuse(
    File "egress.py", line 317, in refuse / raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Expected (AWS):
- s3c.get_access_grants_instance(AccountId=<account>) is delivered to '<account>.<endpoint authority>' (model: @endpoint hostPrefix "{AccountId}."). With no instance in the account it refuses with Code='AccessGrantsInstanceNotExistsError', Message='Access Grants Instance does not exist' (fixed text, no variable part).
- After the stack with AWS::S3::AccessGrantsInstance / AccessGrantsLocation / AccessGrant reaches CREATE_COMPLETE: GetAccessGrantsInstance returns 200 with AccessGrantsInstanceId='default' and AccessGrantsInstanceArn='arn:<partition>:s3:<region>:<account>:access-grants/default'; ListAccessGrantsLocations(LocationScope='s3://<bucket>/') lists exactly the stack's location with AccessGrantsLocationArn='arn:<partition>:s3:<region>:<account>:access-grants/default/location/<location id>'; ListAccessGrants(GrantScope='s3://<bucket>/data/*') lists exactly the stack's grant with AccessGrantArn='arn:<partition>:s3:<region>:<account>:access-grants/default/grant/<grant id>'; GetAccessGrantsLocation returns LocationScope='s3://<bucket>/' and the IAM role ARN; GetAccessGrant returns Grantee={'GranteeType':'IAM','GranteeIdentifier':<grantee role arn>}, Permission='READ', AccessGrantsLocationConfiguration={'S3SubPrefix':'data/*'} and GrantScope='s3://<bucket>/data/*'.
- After the stack delete: GetAccessGrant refuses NoSuchAccessGrantError / 'The specified access grant does not exist'; GetAccessGrantsLocation refuses NoSuchAccessGrantsLocationError / 'The specified access grants location does not exist'; GetAccessGrantsInstance refuses AccessGrantsInstanceNotExistsError / 'Access Grants Instance does not exist'.

Actual (emulator): none of these calls leaves the client. The host carrying the modeled account-id prefix resolves to nothing, so there is no HTTP status, no error code and no body — the check dies on the precondition read before CloudFormation is touched at all.

## Steps to Reproduce
1. Boot the emulator.
2. Point boto3's s3control client at the emulator endpoint with a 12-digit account id.
3. Call get_access_grants_instance(AccountId='<12-digit account>').
4. Observe botocore address '<account>.<emulator authority>' (per the modeled @endpoint(hostPrefix "{AccountId}.")) and the call fail at resolution: 'the target serves no address for <account>.<authority>' — nothing reaches the emulator, so neither the expected 200 nor the AccessGrantsInstanceNotExistsError refusal is ever observed.
5. Same for get_access_grants_location(AccountId=..., AccessGrantsLocationId=...), get_access_grant(AccountId=..., AccessGrantId=...), list_access_grants_locations(AccountId=..., LocationScope='s3://<bucket>/') and list_access_grants(AccountId=..., GrantScope='s3://<bucket>/data/*').
6. After the fix, those calls must reach the s3control handlers and the full lifecycle must be observable: AccessGrantsInstanceNotExistsError / 'Access Grants Instance does not exist' before the deploy; 200 reads of instance ('default'), location and grant after CREATE_COMPLETE with the ARNs shaped as modeled; and NoSuchAccessGrantError / NoSuchAccessGrantsLocationError / AccessGrantsInstanceNotExistsError after the stack delete.
7. Re-replay cloudformation__s3control.deploy-s3-access-grants-instance-location-grant-lifecycle.
