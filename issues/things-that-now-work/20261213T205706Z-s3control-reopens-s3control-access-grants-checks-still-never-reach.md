Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3control.access-grant-tag-key-over-128-chars-rejected s3control.list-caller-access-grants-scope-without-s3-scheme-rejected
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control.access-grant-tag-key-over-128-chars-rejected|_instance_owned#4|EgressRefused|s3c.get_access_grants_instance(AccountId=ctx.account)
Issue-Key: s3control.list-caller-access-grants-scope-without-s3-scheme-rejected|_instance#17|EgressRefused|s3c.get_access_grants_instance(AccountId=account)
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 40fe90adf792742b13cc49928526afc48e5597b6

# REOPENS: s3control Access Grants checks still never reach the emulator — the modeled {AccountId}. host prefix is still unserved

## Resolution

The emulator half of this cause is implemented and is pinned end to end, and the Access Grants
input validation the issue asks to be re-checked once reachable is now right.

* The account-prefixed address is one this emulator ANSWERS on, over a real socket: the whole
  Access Grants chain (instance, location, grant) is created, read, listed and released at
  `<12-digit account id>.<authority>` for the loopback address, the loopback name, the public
  `s3-control.<region>.amazonaws.com` endpoint and a named host of an operator's own, with the
  bare authority as the control
  (`services/service-com-amazonaws-s3control-awss3controlservicev20180820/tests/all/account_prefixed_address_access_grants_lifecycle.rs`).
  The account a prefixed request names is read from the host label beside the
  `x-amz-account-id` header and authorized ahead of every operation
  (`src/service/authorization.rs`, `tests/all/account_authorization.rs`,
  `tests/all/account_host_prefix_letter_case.rs`).
* `CreateAccessGrant` holds its tag set to the published tag text rules before anything is
  resolved or recorded: a key one character past the 128-character limit is refused
  `400 InvalidRequest` / `Invalid Request` and leaves no grant, while a key exactly at the limit
  is served and reads back whole through `ListTagsForResource` on the grant's ARN
  (`src/state/access_grants_input.rs`, `tests/all/access_grants_input_refusals.rs`).
* `ListCallerAccessGrants` (and `ListAccessGrants`, which binds the same member) refuses a
  `GrantScope` that does not carry the `s3://` scheme with `400 InvalidRequest` and the sentence
  that names that member class — `Invalid grant scope in the request` — which was the one
  divergence this re-check turned up: both listings previously answered the surface's general
  `Invalid Request` sentence. The refusal interpolates nothing the request carried and leaves the
  listing untouched (`src/state/access_grants_input.rs::check_grant_scope`,
  `tests/all/access_grants_grant_scope_refusal.rs`).

What remains is outside this repository and unchanged: an SDK builds the host CLIENT-side from
the modelled `@endpoint(hostPrefix "{AccountId}.")`, and a run may dial only the endpoint under
test, so `<12-digit account id>.<endpoint host>` never becomes a request. No value the emulator
can put in a well-formed `AccountId` (twelve digits) makes that derived host equal the bare
authority, the emulator announces one authority (the one it is bound on) and cannot change the
run's name resolution, and the process certificate names only the loopback addresses it is bound
to (`vendor/server/src/tls_certificate_authority.rs`, read-only here), so a labelled host would
not verify either. The two checks reach a verdict once a run resolves `<label>.<endpoint host>`
to the endpoint under test — the same thing the sibling records need
(`20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md`,
`20261216T221148Z-s3control-reopens-the-modeled-s3control-accountid-host-prefix-is.md`, and
`things-that-now-work/20261202T063641Z-cloudfront-keyvaluestore-the-data-plane-host-a-client-derives-resolves-nowhere.md`,
which records the same platform limitation).

> _Note: this issue was identified against the code base at commit `40fe90adf792742b13cc49928526afc48e5597b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessGrantsInstance

## Description
REOPENS 20261209T152102Z-s3control-access-grants-checks-never-reach-the-emulator.md: its fix left the call refused. That issue is marked fixed and carries the replay keys of both checks below (Issue-Trace-Ids: s3control.access-grant-tag-key-over-128-chars-rejected, s3control.list-caller-access-grants-scope-without-s3-scheme-rejected), yet both still fail on the identical pre-request address refusal, so no s3control Access Grants call is delivered. This is not a new defect; it is the same front door still not serving the modeled host.

This bundle has 1 cause; it must be closed.

Cause 1 of 1: the emulator serves/announces no address for the account-id-prefixed s3control host the API model mandates, so a compliant SDK request for any account-scoped Access Grants operation is never delivered. Failing check ids for this cause: s3control.access-grant-tag-key-over-128-chars-rejected, s3control.list-caller-access-grants-scope-without-s3-scheme-rejected.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml, endpointPrefix 's3-control', sigv4Name 's3'): every account-scoped operation carries @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as both @httpHeader("x-amz-account-id") and @hostLabel (target AccountId, pattern ^\d{12}$). Confirmed on the operations these two checks drive: GetAccessGrantsInstance (GET /v20180820/accessgrantsinstance, endpoint.hostPrefix "{AccountId}."), CreateAccessGrant (POST /v20180820/accessgrantsinstance/grant, endpoint.hostPrefix "{AccountId}."), ListCallerAccessGrants (GET /v20180820/accessgrantsinstance/caller/grants, endpoint.hostPrefix "{AccountId}."). An AWS SDK therefore prepends the caller's 12-digit account id and a dot to the resolved endpoint authority for every such call: against real AWS the request goes to <account-id>.s3-control.<region>.amazonaws.com, and against a custom endpoint authority to <account-id>.<that authority>, which AWS answers with the operation's modeled 200 body or its modeled refusal. The '<12-digit account id>.' segment is fixed only in its position; its value comes from the request's AccountId member.

Emulator: the emulator offers only the bare endpoint authority it is reached on. When the SDK applies the modeled host prefix the address is refused before any HTTP request is made: 'CapabilityNotOffered: the target serves no address for <account-id>.<endpoint-host>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<endpoint-host>' is not the endpoint under test (<endpoint-host>); an emulator run may reach only the emulator". No HTTP status, no error code and no body is produced — the emulator announces an address other than the one it is reached on for the host its own API contract requires clients to use. (In this run the refused host was 000000000000.127.0.0.1; the account id and loopback authority are per-environment values, the requirement is that <AccountId>.<served authority> is served and routed, not those literals.)

Why: every SDK/CLI client of s3control Access Grants remains unusable against the emulator — boto3, the AWS CLI and every other SDK apply the modeled hostPrefix unconditionally, so a client gets an address-resolution/connection failure instead of a response. The behaviors these checks assert stay unverifiable: CreateAccessGrant with a 129-character tag key must be refused with Error.Code 'InvalidRequest' and Error.Message 'Invalid Request' (fixed text for this error class; no request-derived values) leaving no grant in the scope, while the same request with a 128-character key succeeds and the grant reads that full key back through ListTagsForResource; and ListCallerAccessGrants must refuse a GrantScope lacking the 's3://' scheme with Error.Code 'InvalidRequest' and Error.Message 'Invalid grant scope in the request' (fixed text; the offending scope is not interpolated), leaving the s3:// listing unchanged.

Fix: the emulator's HTTP front door — the set of hostnames/authorities it announces it serves and its host-based request dispatch — must accept and route the modeled '{AccountId}.' host prefix for the s3control endpoint, validating the label against the x-amz-account-id header and the AccountId @hostLabel pattern ^\d{12}$, and land such requests on the same s3control Access Grants handlers a bare-authority request reaches. Once reachable, the CreateAccessGrant tag-key length validation and the ListCallerAccessGrants GrantScope scheme validation in those operations' input validation must be re-checked. Related open issue 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md describes the same front-door defect for 33 other s3control checks but does not carry these two checks' replay keys, so it does not cover them.

Traces: s3control.access-grant-tag-key-over-128-chars-rejected (refused on its first s3control call, GetAccessGrantsInstance in _instance_owned) and s3control.list-caller-access-grants-scope-without-s3-scheme-rejected (same refusal, GetAccessGrantsInstance in _instance).

## Evidence
Behavioral suite this run: 0/62 passed (0.0%); s3control 0/39. The two s3control checks not owned by an open issue both report the same pre-request failure, and both appear in the Issue-Trace-Ids/Issue-Key list of the already-fixed 20261209T152102Z-s3control-access-grants-checks-never-reach-the-emulator.md:

  #### [mismatch] s3control.access-grant-tag-key-over-128-chars-rejected
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(...)
    File "egress.py", line 317, in refuse -> raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

  #### [mismatch] s3control.list-caller-access-grants-scope-without-s3-scheme-rejected
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    (identical EgressRefused trace)

Expected: the SDK call reaches the emulator. Per the on-disk model, botocore resolves the host for each of these operations as '<AccountId>.' + the endpoint authority (GetAccessGrantsInstance, CreateAccessGrant and ListCallerAccessGrants all carry endpoint.hostPrefix "{AccountId}."; AccountId is @hostLabel with pattern ^\d{12}$ and @httpHeader x-amz-account-id), and that host answers — GetAccessGrantsInstance with 200 and AccessGrantsInstanceArn matching ^arn:[a-z\-]+:s3:[a-z0-9\-]+:\d{12}:access\-grants\/[a-zA-Z0-9\-]+$ or the refusal AccessGrantsInstanceNotExistsError; CreateAccessGrant with a 129-character tag key refused ('InvalidRequest', 'Invalid Request'), and with a 128-character key 200 carrying an AccessGrantId matching ^[a-zA-Z0-9\-]+$ and an AccessGrantArn of the modeled access-grants grant form; ListCallerAccessGrants with a scheme-less GrantScope refused ('InvalidRequest', 'Invalid grant scope in the request').

Actual: nothing is served on the host-prefixed address, so the call fails at address resolution — no HTTP status, no error code, no body. The account id (000000000000) and authority (127.0.0.1) in the message are per-run values; the fixed requirement is that the served authority prefixed with '<12-digit account id>.' is served and dispatched to the s3control handlers.

## Steps to Reproduce
1. Clone the repo and boot the emulator; confirm the s3control endpoint answers on the bare authority (e.g. GET /v20180820/accessgrantsinstance with header x-amz-account-id: <12-digit account id>).
2. With boto3, create an s3control client against the emulator's endpoint and call any account-scoped Access Grants operation, e.g. s3control.get_access_grants_instance(AccountId=<account id>), s3control.create_access_grant(...) or s3control.list_caller_access_grants(AccountId=<account id>, GrantScope='s3://<bucket>/').
3. Observe that botocore applies the modeled @endpoint(hostPrefix "{AccountId}.") and addresses '<account id>.<emulator authority>'; the request never reaches the emulator — under the harness it is refused with 'CapabilityNotOffered: the target serves no address for <account id>.<authority>' and simparity.egress.EgressRefused.
4. After the fix, the same call must be routed to the s3control handlers (host prefix accepted, validated against x-amz-account-id and the ^\d{12}$ label pattern) and answer the operation's modeled response.
5. Then verify the two assertions: CreateAccessGrant with a 129-character tag key is refused ('InvalidRequest', 'Invalid Request') and leaves no grant in the scope, while a 128-character key succeeds and round-trips through ListTagsForResource; and ListCallerAccessGrants refuses a GrantScope without the 's3://' scheme with ('InvalidRequest', 'Invalid grant scope in the request') while the s3:// scope still lists the caller's grant.
6. Re-replay s3control.access-grant-tag-key-over-128-chars-rejected and s3control.list-caller-access-grants-scope-without-s3-scheme-rejected.
