Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: omics.deleted-s3-access-policy-denies-read-set-download-rejected
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics.deleted-s3-access-policy-denies-read-set-download-rejected|_s3_get#25|EgressRefused|return "ok", s3.get_object(Bucket=bucket, Key=key)["Body"].read()
Issue-Commit: de71afc6a04dccee2df36a0e919437496f95575b
Issue-Split-From: issues/things-that-now-work/20261209T135738Z-omics-3-net-new-root-causes-reference-import.md

# omics: the S3 access point a sequence store announces is not addressable at the endpoint the emulator is reached on

> _Note: this was cause 2 of 3 of
> `20261209T135738Z-omics-3-net-new-root-causes-reference-import.md`, identified against the
> code base at commit `de71afc6a04dccee2df36a0e919437496f95575b`. Causes 1 and 3 of that
> report are fixed; this one is not, so it is filed on its own with its trace id and its
> replay key, and stays filed as not working. If you are an issue fixer working on this, the
> code base you are currently working in can have drifted, so you might need to trace the
> issue back to the current code base._

## Operation
GetSequenceStore

## Description
The S3 access point a sequence store announces is not served at the endpoint the emulator is
reached on, so no read-set object can be fetched through it.

AWS: Smithy: CreateSequenceStore/GetSequenceStore output s3Access (SequenceStoreS3Access) with
s3AccessPointArn (pattern ^arn:[^:]*:s3:[^:]*:[^:]*:accesspoint/.*$) and s3Uri. AWS mints a real
S3 access point for the store, and an S3 client that passes that ARN as Bucket= reaches it (the
SDK rewrites the ARN into the access point's own host) and downloads the read-set object under
the key <account>/sequenceStore/<storeId>/readSet/<readSetId>/... . With the store's default S3
access policy in place the owner's GetObject succeeds; after DeleteS3AccessPolicy the same
GetObject is refused 403 with code 'AccessDenied' and message 'Access Denied' (fixed text), and
succeeds again once PutS3AccessPolicy restores an owner-read policy.

Emulator: the request never leaves the client: the access point host the SDK derives from the
announced ARN ('<accessPointName>-<accountId>.<endpoint-host>') is not an address the emulator
serves, and the run is refused with 'the target serves no address for
<accessPointName>-<accountId>.<endpoint-host>'. The concrete host, account id and store id in
that message are per-run values; the requirement is that the access point the emulator announces
be addressable at the emulator's own S3 endpoint and serve the store's objects there.

Why: the entire S3-access data plane of a sequence store is unusable: a client that follows
s3Access.s3AccessPointArn (or files.*.s3Access.s3Uri) to download reads, and any test of the
store's S3 access policy (PutS3AccessPolicy / GetS3AccessPolicy / DeleteS3AccessPolicy
allow-vs-deny behavior), cannot issue a single request.

Fix: the sequence-store S3 access path together with the emulator's S3 front door — either
announce an access point the emulator's S3 endpoint answers for, or accept access-point-addressed
requests for the announced ARN at that endpoint, and apply the store's S3 access policy to them
(allow by default, 403 AccessDenied 'Access Denied' once the policy is deleted). Related
already-fixed work on the same member:
20261204T032030Z-omics-createsequencestore-response-drops-propagatedsetleveltags-and-mints-an.md
(ARN derivation) and 20261124T171120Z-omics-getreadsetmetadata-returns-a-malformed-sequence-store-s3.md.

## What has already been established about it

An attempt to fix it as part of the bundled report found the request is refused BEFORE it leaves
the client, so no emulator response is involved:

* Given `Bucket=<access point ARN>`, the AWS SDK addresses an access point virtual-host style:
  it rewrites the request host to `<access-point-name>-<account-id>.<endpoint-host>`. There is
  no path-style form for an access point ARN, and the prefix is unconditional for every value
  the modelled `S3AccessPointArn` pattern admits — so no ARN the emulator can announce derives
  a host equal to the endpoint it is reached on.
* Under a literal-IP endpoint (the run reported `127.0.0.1`), a name beneath that address
  resolves nowhere, and the run refuses the dial: "is not the endpoint under test (127.0.0.1)".

So serving this needs the emulator to be reachable at a host name whose subdomains the client can
dial — a property of how the emulator is addressed rather than of a handler. A fixer picking this
up should establish that first; changing the announced ARN alone cannot make the recorded client
reach the emulator, and announcing an address nothing serves is not a fix.

## Evidence
S3 GetObject through the store's access point ARN — expected 200 with the uploaded bytes under
the default policy (and 403 'AccessDenied'/'Access Denied' after DeleteS3AccessPolicy); got no
HTTP exchange at all: 'EgressRefused: egress refused: <accessPointName>-<accountId>.<endpoint-host>
is not the endpoint under test (<endpoint-host>); ... If the host came from a URL the emulator
returned, the emulator announces an address other than the endpoint it is reached on' (observed
host '000000000000-1000000000-000000000000.127.0.0.1').

## Steps to Reproduce
CreateSequenceStore, upload a read set (CreateMultipartReadSetUpload / UploadReadSetPart /
CompleteMultipartReadSetUpload), take s3Access.s3AccessPointArn from the create response and call
S3 GetObject with Bucket=<that ARN> and Key=<account>/sequenceStore/<storeId>/readSet/<readSetId>/...
— the SDK's access-point host is not served by the emulator. Replay check
omics.deleted-s3-access-policy-denies-read-set-download-rejected.
