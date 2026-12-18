Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3control.directory-bucket-access-point-listing-excludes-general-purpose
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control.directory-bucket-access-point-listing-excludes-general-purpose|run#10|EgressRefused|s3c.create_access_point(AccountId=account, Name=first, Bucket=bucket)
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 41031304aeb643fafcecfc7eb9a2a6051dcb2b65

# REOPENS: s3control's modeled {AccountId}. host prefix is still unserved — the directory-bucket access-point listing check never reaches the emulator (1 cause)

> _Note: this issue was identified against the code base at commit `41031304aeb643fafcecfc7eb9a2a6051dcb2b65`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccessPointsForDirectoryBuckets

## Description
REOPENS 20261213T205706Z-s3control-reopens-s3control-access-grants-checks-still-never-reach.md: its fix left the call refused. That issue (and the earlier fixed 20261209T152102Z-s3control-access-grants-checks-never-reach-the-emulator.md, 20261127T121521Z-s3control-the-accountid-host-prefix-is-unserved-so.md) claimed to make the modeled account-id-prefixed s3control host reachable; an SDK-compliant s3control call is still refused before any HTTP request is made. This bundle has 1 cause; it must be closed.

Cause 1 of 1: the emulator announces/serves no address for the account-id-prefixed s3control authority that the API contract makes every SDK use, so none of this check's s3control calls (ListAccessPointsForDirectoryBuckets, CreateAccessPoint, ListAccessPoints, DeleteAccessPoint, GetAccessPoint) is ever delivered. Failing check id: s3control.directory-bucket-access-point-listing-excludes-general-purpose.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml, sigv4Name 's3'): the account-scoped operations this check drives carry @endpoint(hostPrefix: "{AccountId}.") and bind AccountId as both @httpHeader("x-amz-account-id") and @hostLabel (target AccountId, pattern ^\d{12}$) — ListAccessPoints (GET /v20180820/accesspoint, endpoint.hostPrefix "{AccountId}."), GetAccessPoint (GET /v20180820/accesspoint/{Name}, endpoint.hostPrefix "{AccountId}."), CreateAccessPoint and DeleteAccessPoint likewise; ListAccessPointsForDirectoryBuckets (GET /v20180820/accesspointfordirectory) binds AccountId as @hostLabel/@httpHeader and is resolved by the same account-id-prefixed s3control endpoint rule. An AWS SDK therefore addresses '<12-digit account id>.' + the resolved endpoint authority for these calls: against real AWS <account-id>.s3-control.<region>.amazonaws.com, and against a custom endpoint authority <account-id>.<that authority>, and AWS answers there with the operation's modeled 200 body or its modeled refusal. The account id is fixed text only in its position — its value comes from the request's AccountId member (here, the account the harness's STS GetCallerIdentity reports); the authority is whatever endpoint the client was configured with. Behaviour this check asserts once it can reach the service (recorded behavior only for the listing semantics): a general-purpose access point appears in ListAccessPoints but never in ListAccessPointsForDirectoryBuckets, the directory-bucket listing is unperturbed by creating/deleting general-purpose access points, and GetAccessPoint on a deleted name refuses with code NoSuchAccessPoint and the fixed message text "The specified accesspoint does not exist" (that message is entirely fixed text — it interpolates no request value).

Emulator: the emulator offers only the bare authority it is reached on. When the SDK applies the modeled account-id host prefix, the address is refused before any HTTP request leaves the client: 'CapabilityNotOffered: the target serves no address for <account-id>.<endpoint-host>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<endpoint-host>' is not the endpoint under test (<endpoint-host>); an emulator run may reach only the emulator". No HTTP status, no error code and no body is produced. (In this run the host was 000000000000.127.0.0.1 — the account id and the loopback authority are per-environment values, not the requirement; the requirement is that <AccountId>.<served authority> is served.) The ListAccessPointsForDirectoryBuckets handler itself now exists (its scaffold-stub issue 20261215T150054Z-s3control-listaccesspointsfordirectorybuckets-stub.md is fixed), so the handler is reachable only over the bare authority, never over the address the SDK actually uses.

Why: every SDK/CLI client of s3control is unusable against the emulator for these operations. boto3, the AWS CLI and the other SDKs apply the modeled hostPrefix / account-id endpoint rule unconditionally, so a client gets an address-resolution failure instead of a response — it can neither list directory-bucket access points nor distinguish them from general-purpose ones, and the whole service reads as unreachable rather than as answering.

Fix: the emulator's HTTP front door — the hostnames/authorities it announces it serves and its host-based request dispatch — must accept and route the '{AccountId}.' host prefix for the s3control endpoint (stripping it and validating it against the x-amz-account-id header and the AccountId @hostLabel pattern ^\d{12}$) so a host-prefixed request lands on the same s3control handlers as a bare-authority request. The open issue 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md describes this same front-door cause for a different set of s3control checks and explicitly excludes this one (it was owned by the now-fixed ListAccessPointsForDirectoryBuckets stub issue at the time), so this check is not covered by it and is filed here; closing either without the other leaves this check refused.

Traces: s3control.directory-bucket-access-point-listing-excludes-general-purpose (the only s3control failure in this replay not already owned by an open issue).

## Evidence
Behavioral suite: 3/88 passed (3.4%); s3control 0/48. The one unowned s3control check fails with a pre-request address refusal:

  #### [mismatch] s3control.directory-bucket-access-point-listing-excludes-general-purpose
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(...)
    File "egress.py", line 317, in refuse -> raise EgressRefused(...)
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Expected: the call reaches the emulator. Per the Smithy model, botocore resolves the host for these s3control operations as '<AccountId>.' + the endpoint authority (ListAccessPoints and GetAccessPoint both carry endpoint.hostPrefix "{AccountId}."; AccountId is @hostLabel with pattern ^\d{12}$ and @httpHeader x-amz-account-id on ListAccessPointsForDirectoryBuckets too), and AWS answers that host: ListAccessPoints 200 with the new access point present, ListAccessPointsForDirectoryBuckets 200 with an AccessPointList unchanged from its pre-create baseline, and GetAccessPoint on the deleted name 404 with Error.Code NoSuchAccessPoint and Error.Message "The specified accesspoint does not exist".

Actual: no HTTP status, no error code and no body — the request is refused at address resolution because the emulator serves nothing on the account-id-prefixed authority its own API contract requires clients to use. The account id (000000000000) and authority (127.0.0.1) in the message are per-run values; the fixed part of the requirement is that '<12-digit account id>.' + the served authority must itself be served.

That the handler exists is shown by the now-fixed scaffold issue 20261215T150054Z-s3control-listaccesspointsfordirectorybuckets-stub.md and by wire-corpus traffic that reaches s3control over the bare authority; only the host-prefixed address is unserved.

## Steps to Reproduce
1. Clone the repo and boot the emulator; confirm s3control answers on the bare authority, e.g. GET /v20180820/accesspointfordirectory with header 'x-amz-account-id: <12-digit account id>'.
2. With boto3, build an s3control client against the emulator endpoint and call s3control.list_access_points_for_directory_buckets(AccountId=<account id>) (and s3control.create_access_point(AccountId=<account id>, Name=<name>, Bucket=<bucket>) / s3control.list_access_points(AccountId=<account id>)).
3. Observe that botocore addresses '<account id>.<emulator authority>' per the modeled @endpoint(hostPrefix "{AccountId}.") / account-id endpoint rule, and the request never reaches the emulator — under the harness it is refused with 'CapabilityNotOffered: the target serves no address for <account id>.<authority>' and simparity.egress.EgressRefused.
4. After the fix the host-prefixed request must be accepted, the prefix validated against x-amz-account-id and the ^\d{12}$ label pattern, and routed to the same s3control handlers: ListAccessPoints must list the created general-purpose access point, ListAccessPointsForDirectoryBuckets must never list it and must stay byte-identical to its pre-create baseline across create/second-create/delete, and GetAccessPoint on the deleted name must refuse with NoSuchAccessPoint and message 'The specified accesspoint does not exist'.
5. Re-replay s3control.directory-bucket-access-point-listing-excludes-general-purpose to confirm.
