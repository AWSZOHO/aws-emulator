Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-and-snapshot-listing-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-created-at-epoch-seconds lightsail-key-pair-created-at-epoch-seconds
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetDiskSnapshots|2xx->2xx|$.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/ee7a658b-bc96-4f5a-5df7-69a2bf323b95"].location.availabilityZone
Issue-Key: lightsail|GetDisks|2xx->2xx|$.disks[name="sim2real-probe-lsdk-78baa8be"].supportCode
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-b5236147"].fingerprint
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-b5236147"].supportCode
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 51e3fe6283add6ba0b8125ef32fd54694e81ba48

# lightsail plural list projections serve minted supportCode, fingerprint and a zonal snapshot location

> _Note: this issue was identified against the code base at commit `51e3fe6283add6ba0b8125ef32fd54694e81ba48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDiskSnapshots

## Description
3 net-new causes sharing ONE fault: Lightsail's *plural* list projections (GetDiskSnapshots, GetDisks, GetKeyPairs) serve member values the emulator mints locally instead of the values AWS reports — an opaque supportCode, the RSA key fingerprint, and the zone-independent scope of a non-zonal snapshot. All three are HTTP 200 vs 200 body mismatches on members whose SHAPE the fixtures assert. A fixer must close all 3 causes below before submitting.

Note on related open issues: two open issues describe the same underlying faults for the *singular* reads and for other operations — 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md and 20261211T084212Z-lightsail-operation-location-reports-the-resource-zone-instead.md. Neither carries the replay keys below: their Issue-Key entries embed a per-run resource name/ARN (e.g. `$.disks[name="sim2real-probe-lsdk-fb5376c1"].supportCode`, `$.diskSnapshots[arn="...44ca29bd..."].location.availabilityZone`) that does not join to this replay's names, so the replay reports these clusters as unowned. They are filed here so they are re-replayed and closed explicitly; a fixer who fixes the shared state/projection helpers will likely close them together with those issues, but must confirm by replaying the traces named per cause.

Cause 1 of 3: GetDiskSnapshots (lightsail-disk-and-snapshot-listing-lifecycle, task#7).
AWS: a Lightsail disk snapshot is not zonal. Smithy: DiskSnapshot.location -> ResourceLocation{availabilityZone ('The Availability Zone. Follows the format us-east-2a (case-sensitive)'), regionName}; the recording shows each listed snapshot's location.availabilityZone as the zone-independent scope 'all' (recorded behavior for this member).
Emulator: serves the source disk's own zone for every listed snapshot (recording: 'us-west-2a' where 'all' was recorded).
Why: a client that places a restore, filters snapshots, or colocates resources by reading the listed snapshot's availabilityZone concludes the snapshot is pinned to one zone and restores or schedules into the wrong place; the listing also contradicts what the mutating call reported.
Fix: the DiskSnapshot record in state (written by CreateDiskSnapshot/CopySnapshot) must store the zone-independent scope, and the GetDiskSnapshots list projection must serve that stored scope rather than the source disk's zone.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7.

Cause 2 of 3: GetDisks (lightsail-disk-created-at-epoch-seconds, task#4).
AWS: Smithy Disk.supportCode (target string) — 'The support code. Include this code in your email to support when you have questions about an instance or another resource in Lightsail. This code enables our support team to look up your Lightsail information.' It is an OPAQUE support-lookup code; the recording fixes its shape, which is not a composition of the caller's account id and the resource's own uuid.
Emulator: each listed disk's supportCode is '<12-digit account id>/<resource uuid>' (recording: '000000000000/50c78de6-e535-df7f-38de-9a68f12fa6bd' — the account id and that run's disk uuid are per-run values filling the template; the defect is the form).
Why: a client that stores or displays the support code records a value in the wrong form, anything that parses it breaks, and the resource's internal uuid leaks into a field AWS does not key that way.
Fix: the support-code minting helper in the lightsail state module (used by every resource record) must produce AWS's opaque code shape, and the GetDisks list projection must serve it.
Traces: lightsail-disk-created-at-epoch-seconds#task#4.

Cause 3 of 3: GetKeyPairs (lightsail-key-pair-created-at-epoch-seconds, task#3).
AWS: Smithy KeyPair.fingerprint (target Base64) — 'The RSA fingerprint of the key pair'; KeyPair.supportCode as in cause 2. The recording fixes the shape of both members on each listed key pair.
Emulator: fingerprint is a colon-separated hex MD5 digest (recording: 'ff:54:b2:bc:13:a0:73:66:6f:4e:dc:d5:96:1a:af:91'), and supportCode is the '<account id>/<resource uuid>' form (recording: '000000000000/e3702301-1d72-7578-bb02-1d6b89bcc9ff'). Both literals are per-run values; the defect is the form of each.
Why: a client that compares the listed fingerprint with the fingerprint it computes from the public key it holds never matches, so key identity cannot be verified from a listing; the support code is unusable as above.
Fix: the key-pair record in state (written by CreateKeyPair/ImportKeyPair) must store the fingerprint in the modelled Base64 form and the opaque support code, and the GetKeyPairs list projection must serve them.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#3.

## Evidence
All 3 clusters replayed against the emulator built from this checkout; every one is HTTP 200 expected vs HTTP 200 actual with a body member mismatch (no status or error-code divergence).

1. GetDiskSnapshots — lightsail-disk-and-snapshot-listing-lifecycle#task#7: $.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/<snapshot uuid>"].location.availabilityZone: value_mismatch — expected 'all', got 'us-west-2a' (the source disk's zone). The ARN and zone are this run's values; the requirement is that a non-zonal snapshot reports the zone-independent scope.

2. GetDisks — lightsail-disk-created-at-epoch-seconds#task#4: $.disks[name="sim2real-probe-lsdk-78baa8be"].supportCode: value_mismatch — expected the recorded support-code shape ('<shaped-not-asserted>' in the fixture: the shape, not a literal, is asserted), got '000000000000/50c78de6-e535-df7f-38de-9a68f12fa6bd'. Fixed part of the defect: the value is '<account id>/<uuid>'; the account id, disk name and uuid are per-run.

3. GetKeyPairs — lightsail-key-pair-created-at-epoch-seconds#task#3: $.keyPairs[name="sim2real-probe-lskp-b5236147"].fingerprint: value_mismatch — expected the recorded RSA-fingerprint shape, got 'ff:54:b2:bc:13:a0:73:66:6f:4e:dc:d5:96:1a:af:91'; $.keyPairs[name="sim2real-probe-lskp-b5236147"].supportCode: value_mismatch — expected the recorded support-code shape, got '000000000000/e3702301-1d72-7578-bb02-1d6b89bcc9ff'.

Smithy cited: com.amazonaws.lightsail#Disk.supportCode, com.amazonaws.lightsail#KeyPair.supportCode, com.amazonaws.lightsail#KeyPair.fingerprint (target Base64, 'The RSA fingerprint of the key pair'), com.amazonaws.lightsail#DiskSnapshot.location -> com.amazonaws.lightsail#ResourceLocation{availabilityZone, regionName}.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it; point a lightsail client at the data listener.
2. Replay the wire fixtures/steps named under each cause: lightsail-disk-and-snapshot-listing-lifecycle#task#7, lightsail-disk-created-at-epoch-seconds#task#4, lightsail-key-pair-created-at-epoch-seconds#task#3.
3. Or by hand:
   a. CreateDisk in <region>a, CreateDiskSnapshot from it, then GetDiskSnapshots and read each snapshot's location.availabilityZone — it is '<region>a' where AWS reports the zone-independent scope 'all'.
   b. GetDisks and read each disk's supportCode — it is '<account id>/<disk uuid>' instead of AWS's opaque support code.
   c. CreateKeyPair, then GetKeyPairs and read the listed key pair's fingerprint (a colon-separated hex MD5 digest, not the modelled Base64 RSA fingerprint of the returned public key) and supportCode (same '<account id>/<uuid>' form).
