Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-and-snapshot-listing-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-created-at-epoch-seconds lightsail-key-pair-created-at-epoch-seconds lightsail-bucket-created-at-epoch-seconds lightsail-research-computer-gui-session-stop
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetDiskSnapshots|2xx->2xx|$.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/dd6348fa-8073-c18c-ba23-614db50c0eaf"].location.availabilityZone
Issue-Key: lightsail|GetDisks|2xx->2xx|$.disks[name="sim2real-probe-lsdk-ebfe67b4"].supportCode
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-39ed08ee"].fingerprint
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-39ed08ee"].supportCode
Issue-Key: lightsail|DeleteBucket|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|GetOperation|2xx->2xx|$.operation.operationDetails
Issue-Related: 20261211T084212Z-lightsail-operation-location-reports-the-resource-zone-instead.md
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: da58cd50aa812d8037430fdf29f2658443edf1fe

# lightsail response projections serve locally minted member values where AWS publishes opaque codes, regional scopes and operation detail text

> _Note: this issue was identified against the code base at commit `da58cd50aa812d8037430fdf29f2658443edf1fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDiskSnapshots, GetDisks, GetKeyPairs, DeleteBucket, GetOperation

## Description
5 net-new wire causes, all service=lightsail, all HTTP 200 vs 200 body divergences sharing ONE fault: a lightsail response projection fills a modelled member with a value the emulator MINTS or COPIES from the nearest handy record (the source disk's zone, the resource's own uuid, an MD5-style hex digest, the request's bucket name, or nothing at all) instead of the value AWS publishes for that member. The status and the structure are right in every case; the member's value is of a form AWS never serves. A fixer must close ALL 5 causes below before submitting.

Cause 1 of 5: GetDiskSnapshots publishes the source disk's Availability Zone instead of the snapshot's regional scope (fixture lightsail-disk-and-snapshot-listing-lifecycle, step task#7).
AWS: Smithy DiskSnapshot.location targets ResourceLocation (availabilityZone: string, regionName: RegionName enum), documented "The AWS Region and Availability Zone where the disk snapshot was created"; ResourceLocation.availabilityZone is documented "The Availability Zone. Follows the format us-east-2a (case-sensitive)". Recorded behavior: a disk snapshot read back through GetDiskSnapshots carries location.availabilityZone = the fixed non-zonal token 'all', with regionName the Region the request was signed for. A Lightsail disk snapshot is Region-scoped rather than zone-pinned, so 'all' is AWS's fixed token for that scope, not a per-run value.
Emulator: location.availabilityZone is the Availability Zone of the disk the snapshot was taken from (in this replay 'us-west-2a', that run's disk zone). The snapshot record inherits the source disk's location when it is written and the list read serves the stored record verbatim.
Why: a client that reasons about where a snapshot can be restored sees a Region-wide snapshot as pinned to one zone, so cross-zone restore and placement logic wrongly excludes it, and zone-grouped inventory files the snapshot under a zone AWS never reports for it.
Fix: the disk-snapshot record written by CreateDiskSnapshot (and the snapshot-copy path) in the service's state module must set location.availabilityZone to the regional token instead of copying the source disk's zone; the snapshot read view served by GetDiskSnapshots/GetDiskSnapshot then serves it.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7.

Cause 2 of 5: GetDisks publishes supportCode as '<account id>/<resource uuid>' (fixture lightsail-disk-created-at-epoch-seconds, step task#4).
AWS: Smithy Disk.supportCode (target string) — "The support code. Include this code in your email to support when you have questions about an instance or another resource in Lightsail. This code enables our support team to look up your Lightsail information." It is an OPAQUE support-lookup code. The fixture asserts the member's SHAPE (the expected side is a shape placeholder, not a recorded literal) and the emulator's value fails that assertion: AWS's code is not a composition of the caller's account id and the resource's own internal identifier.
Emulator: the listed disk's supportCode is the caller's 12-digit account id, a '/', and the disk's internal uuid (this replay '000000000000/22c54cd9-1236-a6a7-f130-80e47c9b8d48'). The account id, the disk name in the assertion path and the uuid are per-run values; the requirement is the FORM of the code.
Why: a client that stores, displays or forwards the support code records a value in the wrong form, anything treating the code as account-independent breaks, and the resource's internal uuid leaks into a field AWS does not key that way.
Fix: the support-code minting helper in the service's state module (shared by every resource record) must produce AWS's opaque support-code form; the GetDisks projection serves it from the stored record.
Traces: lightsail-disk-created-at-epoch-seconds#task#4.

Cause 3 of 5: GetKeyPairs publishes an off-shape fingerprint alongside the same minted supportCode (fixture lightsail-key-pair-created-at-epoch-seconds, step task#3).
AWS: Smithy KeyPair.fingerprint targets Base64, documented "The RSA fingerprint of the key pair"; KeyPair.supportCode is the same opaque support code as cause 2. The fixture asserts both members' shapes (a shape placeholder on each expected side); AWS publishes the fingerprint in the modelled Base64 form.
Emulator: fingerprint is a colon-separated hex digest (this replay '60:dd:79:36:95:7b:13:3b:a8:b1:82:1a:b7:07:e3:28') and supportCode is '<account id>/<uuid>' (this replay '000000000000/fddf09fa-7bb2-742c-0126-6d6cfe2a51b3'); both fail the shape assertion, and both literals are per-run values — the requirement is the form.
Why: a client that compares the reported fingerprint against the fingerprint it computes from the public key it holds never matches, so key identity cannot be verified; the support code is wrong exactly as in cause 2.
Fix: the key-pair record in the service's state module, as written by CreateKeyPair/ImportKeyPair, must store the fingerprint in the modelled Base64 form and use the corrected support-code helper; the GetKeyPairs projection serves both from that record.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#3.

Cause 4 of 5: DeleteBucket's Operation record reports the request's bucket name as operationDetails (fixture lightsail-bucket-created-at-epoch-seconds, step task#3).
AWS: Smithy Operation.operationDetails (target string) — "Details about the operation (Debian-1GB-Ohio-1)", i.e. a detail token about what the operation acted on, while the resource the operation targets is already reported separately in Operation.resourceName (ResourceName) and Operation.resourceType. The fixture asserts this member's SHAPE (shape placeholder on the expected side) and the emulator's value fails it, so AWS's operationDetails for a bucket operation is not the bucket's own name. Hypothesis: AWS carries a bundle/asset-style detail token there (as the model's own example shows) and leaves the name to resourceName.
Emulator: operations[0].operationDetails is literally the bucketName taken from the request (this replay 'sim2real-probe-lsbk-d0875f50', a per-run generated name), duplicating resourceName.
Why: a client that reads operationDetails to learn what the operation actually did — which bundle, image or asset was involved — gets the resource name it already had, so operation history carries no detail, and a client that distinguishes the two members sees them collapse into one.
Fix: the Operation builder used by the bucket handlers (DeleteBucket and its CreateBucket/UpdateBucket siblings) must populate operationDetails from the operation's detail rather than echoing the request's bucket name.
Traces: lightsail-bucket-created-at-epoch-seconds#task#3.

Cause 5 of 5: GetOperation serves the resource's zone as the operation's location and an empty operationDetails for a completed GUI-session operation (fixture lightsail-research-computer-gui-session-stop, step task#8).
AWS: Smithy Operation.location targets ResourceLocation and is documented "The Amazon Web Services Region and Availability Zone"; Operation.operationDetails is "Details about the operation". Recorded behavior: for a non-zonal operation such as StopGUISession the operation record's location.availabilityZone is the Region token the request was signed for (this replay 'us-west-2'), not a zone suffix, and once the operation is terminal operationDetails carries the completion sentence whose fixed text is " is now completed" with the operation type as its variable part — recorded here as 'StopGUISession is now completed'.
Emulator: location.availabilityZone is 'us-west-2a', the Availability Zone of the instance the operation ran against, and operationDetails is the empty string.
Why: a client polling GetOperation to learn how an asynchronous call finished gets no detail text at all, so progress/completion reporting built on that member is blank; and a client that reads an operation's location as the operation's scope attributes a Region-scoped operation to a single zone.
Fix: the Operation record written by the GUI-session handlers (and the shared Operation builder/state they use) must set location from the operation's scope rather than copying the target resource's zone, and must fill operationDetails with the completion detail when the operation reaches a terminal status; GetOperation serves the stored record.
Traces: lightsail-research-computer-gui-session-stop#task#8.

Open issues that look similar but do NOT carry these replay keys, so none of them gates these five steps: 20261211T181217Z-lightsail-list-read-projections-mint-off-shape-supportcode.md, 20261211T140207Z-lightsail-disk-snapshot-zone-supportcode-and-key-pair.md, 20261211T102908Z-lightsail-read-projections-diverge-from-aws-empty-container.md and 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md describe the supportCode/fingerprint/snapshot-zone family in prose, but their recorded replay keys embed earlier runs' generated resource names and snapshot ARNs, which differ every run, so this replay reports causes 1-3 as unowned (owned_by empty). 20261211T084212Z-lightsail-operation-location-reports-the-resource-zone-instead.md and 20261211T084212Z-lightsail-operation-returning-calls-publish-one-operation-where.md concern Operation.location and operation cardinality on other operations and do not carry the GetOperation or DeleteBucket keys of causes 4-5. Fixing the shared helpers closes those issues' corresponding causes too.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: 71 fixtures replayed, 561 steps, 428 passed, 132 mismatched, 1 errored, 0 blocked, score 76.3%, emulator_up true ("/__admin/health answered 200 and the :42423 data listener accepts"), bootstrap_signal false. 94 divergence clusters, every one service=lightsail; 89 are reported owned by open issues and none is stub-blocked. The 5 clusters below are the net-new ones (owned_by empty, stub_path empty), each a 200 vs 200 body mismatch.

1. GetDiskSnapshots — lightsail-disk-and-snapshot-listing-lifecycle#task#7, expected 200 / actual 200, verdict mismatch. Detail: "$.diskSnapshots[arn=\"arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/dd6348fa-8073-c18c-ba23-614db50c0eaf\"].location.availabilityZone: value_mismatch (expected 'all', got 'us-west-2a')". The ARN and the zone literal are this run's values; the requirement is that a disk snapshot's location.availabilityZone is the regional token 'all' while regionName stays the request's Region.

2. GetDisks — lightsail-disk-created-at-epoch-seconds#task#4, expected 200 / actual 200, verdict mismatch. Detail: "$.disks[name=\"sim2real-probe-lsdk-ebfe67b4\"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/22c54cd9-1236-a6a7-f130-80e47c9b8d48')" — the fixture asserts the member's SHAPE (hence the placeholder on the expected side) and the emulator's '<account id>/<uuid>' value fails it.

3. GetKeyPairs — lightsail-key-pair-created-at-epoch-seconds#task#3, expected 200 / actual 200, verdict mismatch. Detail: "$.keyPairs[name=\"sim2real-probe-lskp-39ed08ee\"].fingerprint: value_mismatch (expected '<shaped-not-asserted>', got '60:dd:79:36:95:7b:13:3b:a8:b1:82:1a:b7:07:e3:28')" and "$.keyPairs[name=\"sim2real-probe-lskp-39ed08ee\"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/fddf09fa-7bb2-742c-0126-6d6cfe2a51b3')".

4. DeleteBucket — lightsail-bucket-created-at-epoch-seconds#task#3, expected 200 / actual 200, verdict mismatch. Detail: "$.operations[0].operationDetails: value_mismatch (expected '<shaped-not-asserted>', got 'sim2real-probe-lsbk-d0875f50')" — the emulator echoes the request's bucket name (a per-run generated name) into operationDetails and fails the member's shape assertion. The same member on the CreateBucket step of this fixture diverges the same way and is already owned by 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md; the DeleteBucket cluster is unowned.

5. GetOperation — lightsail-research-computer-gui-session-stop#task#8, expected 200 / actual 200, verdict mismatch. Detail: "$.operation.location.availabilityZone: value_mismatch (expected 'us-west-2', got 'us-west-2a')" and "$.operation.operationDetails: value_mismatch (expected 'StopGUISession is now completed', got '')". In the expected detail text the words " is now completed" are the fixed text and the operation type ('StopGUISession' here) is the variable part; 'us-west-2'/'us-west-2a' are this run's Region and the target instance's zone, so the requirement is that the member carries the operation's Region-level scope rather than the resource's zone.

No cluster in this sweep reported a diverging HTTP status, error code or error message for these five operations — all five are 200 vs 200 body-value divergences. Model citations: DiskSnapshot.location, ResourceLocation.availabilityZone/regionName, Disk.supportCode, KeyPair.supportCode, KeyPair.fingerprint (target Base64), Operation.location, Operation.operationDetails, Operation.resourceName from services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at its data listener (the sweep's health probe answered 200).
2. Replay corpus simparity-wire-aws-v1 and inspect the five steps under Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7, lightsail-disk-created-at-epoch-seconds#task#4, lightsail-key-pair-created-at-epoch-seconds#task#3, lightsail-bucket-created-at-epoch-seconds#task#3, lightsail-research-computer-gui-session-stop#task#8.
3. Cause 1 by hand: CreateDisk in an Availability Zone (e.g. us-west-2a), CreateDiskSnapshot from it, wait until available, then GetDiskSnapshots — the snapshot's location.availabilityZone is the source disk's zone instead of the regional token 'all'. GetDiskSnapshot shows the same value.
4. Cause 2 by hand: CreateDisk, then GetDisks — the listed disk's supportCode is the caller's account id, '/', and the disk's internal uuid.
5. Cause 3 by hand: CreateKeyPair, then GetKeyPairs — the listed key pair's fingerprint is a colon-separated hex digest rather than the modelled Base64 form and its supportCode has the same '<account id>/<uuid>' form; computing the RSA fingerprint of the returned public key never matches the reported value.
6. Cause 4 by hand: CreateBucket, then DeleteBucket, and read operations[0] — operationDetails is the bucketName from the request, duplicating resourceName.
7. Cause 5 by hand: create a research-computer instance, StartGUISession then StopGUISession, take the returned operation id and poll GetOperation until isTerminal — operation.location.availabilityZone is the instance's zone rather than the Region, and operation.operationDetails is empty instead of the '<operation type> is now completed' detail.
