Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-catalog-and-operations-lifecycle
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-catalog-and-operations-lifecycle lightsail-key-pair-created-at-epoch-seconds lightsail-disk-created-at-epoch-seconds lightsail-disk-and-snapshot-listing-lifecycle
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|CreateKeyPair|2xx->2xx|$.publicKeyBase64
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-2c5ae0cd"].fingerprint
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-2c5ae0cd"].supportCode
Issue-Key: lightsail|GetDisks|2xx->2xx|$.disks[name="sim2real-probe-lsdk-796cc5a1"].supportCode
Issue-Key: lightsail|GetDiskSnapshots|2xx->2xx|$.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/220b34c9-607e-2d01-7950-1d38a4f9c803"].location.availabilityZone
Issue-Related: 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 15e6471434512a63e44f165f14628b478834bc18

# lightsail CreateKeyPair publishes OpenSSH-format key material while key-pair, disk and snapshot reads keep minting off-shape identity values

> _Note: this issue was identified against the code base at commit `15e6471434512a63e44f165f14628b478834bc18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKeyPair

## Description
Five net-new wire divergences, all in the lightsail response projections that fill in a resource's identity/locality members. Each cause is a separate member that the emulator synthesises locally in a rendering AWS never publishes, so the recorded shape assertion fails. Related open issues cover OTHER operations/clusters for the same family of members (20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md, 20261212T221239Z-lightsail-getdisksnapshots-getdisks-and-getkeypairs-serve-a-zonal.md, 20261214T083007Z-lightsail-getdisks-getkeypairs-and-getdisksnapshots-list-reads-still.md, 20261211T084212Z-lightsail-operation-location-reports-the-resource-zone-instead.md); none of them carries the replay key for the five clusters below, so they are filed here. There are 5 causes and all 5 must be closed.

Cause 1 of 5: CreateKeyPair.publicKeyBase64 is served in OpenSSH authorized_keys rendering.
AWS: Smithy: CreateKeyPair output member publicKeyBase64 targets com.amazonaws.lightsail#Base64 (a bare base64 blob); privateKeyBase64 targets SensitiveBase64. The recorded response carries a value that the corpus classifies as that base64 shape and asserts by shape, not by value.
Emulator: returns a string in OpenSSH public-key rendering, i.e. an "ssh-rsa " algorithm prefix followed by the key blob ("ssh-rsa AAAAB3NzaC1yc2E..."), which does not satisfy the recorded Base64 shape.
Why: a client that base64-decodes publicKeyBase64 to obtain the DER/OpenSSH key body (the documented contract for a Base64 member) fails to decode, or silently stores a value with an algorithm prefix and whitespace that AWS does not put there.
Fix: the CreateKeyPair handler / its output serializer in the lightsail crate - emit the generated public key encoded as the modeled Base64 member, without the algorithm-name prefix.
Traces: lightsail-catalog-and-operations-lifecycle#setup#1 (status 200 vs 200, $.publicKeyBase64).

Cause 2 of 5: the same off-shape publicKeyBase64 plus an emulator-minted KeyPair.supportCode on the create path.
AWS: Smithy: CreateKeyPair output keyPair targets KeyPair, whose supportCode is documented as "The support code ... this code enables our support team to look up your information" - an opaque AWS-issued code; recorded behavior only for its exact lexical form, and the corpus asserts it by shape.
Emulator: publicKeyBase64 is again the "ssh-rsa ..." rendering, and keyPair.supportCode is minted as "<12-digit-account>/<uuid>" (account id and uuid taken from local state), which does not match the recorded support-code shape.
Why: a client that persists or displays supportCode gets a value whose structure is the emulator's own account/uuid pair rather than an AWS support code, and the key material is still undecodable as base64.
Fix: the CreateKeyPair handler / its output serializer and the shared supportCode projection in lightsail state.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#1 (status 200 vs 200, $.keyPair.supportCode, $.publicKeyBase64).

Cause 3 of 5: GetKeyPairs publishes an MD5 colon-hex fingerprint and a minted supportCode.
AWS: Smithy: KeyPair.fingerprint targets com.amazonaws.lightsail#Base64 and is documented as "The RSA fingerprint of the key pair" - a base64 value, not colon-separated hex; KeyPair.supportCode is the opaque AWS support code described above.
Emulator: fingerprint is rendered as colon-separated hex octets (the MD5-style "xx:xx:...:xx" form used by EC2), and supportCode is again "<account>/<uuid>".
Why: a client comparing the fingerprint returned by GetKeyPairs with one it computed per AWS's base64 contract never matches, so key-pair identification logic breaks.
Fix: the GetKeyPairs read projection / KeyPair serializer in the lightsail crate.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#3 (status 200 vs 200, $.keyPairs[name=...].fingerprint, $.keyPairs[name=...].supportCode).

Cause 4 of 5: GetDisks publishes a minted Disk.supportCode.
AWS: Smithy: Disk.supportCode is documented as the opaque support code AWS issues for the resource; the corpus asserts it by shape.
Emulator: returns "<12-digit-account>/<uuid>" built from local state.
Why: same as cause 2 - the value a client shows to or quotes at support is not an AWS support code.
Fix: the GetDisks read projection / the shared supportCode projection in lightsail state.
Traces: lightsail-disk-created-at-epoch-seconds#task#4 (status 200 vs 200, $.disks[name=...].supportCode).

Cause 5 of 5: GetDiskSnapshots reports the source disk's Availability Zone as the snapshot's location.
AWS: Smithy: DiskSnapshot.location targets ResourceLocation {availabilityZone, regionName}; a disk snapshot is a regional resource, and the recording shows availabilityZone = "all" for the snapshot (recorded behavior; the model only says "The AWS Region and Availability Zone where the disk snapshot was created").
Emulator: copies the source disk's zone into the snapshot's location, so availabilityZone is the zonal value (e.g. the "<region><letter>" zone of the source disk) instead of "all".
Why: a client that keys snapshot placement or cross-zone restore eligibility off location.availabilityZone concludes the snapshot is pinned to one zone, when AWS reports it as region-wide.
Fix: the GetDiskSnapshots read projection / the DiskSnapshot location serializer in lightsail state (snapshot location must be the regional scope, not the source disk's zone).
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7 (status 200 vs 200, $.diskSnapshots[arn=...].location.availabilityZone).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 561 steps, 105 mismatched).

Cause 1 - lightsail-catalog-and-operations-lifecycle#setup#1, CreateKeyPair, expected 200 / actual 200:
  $.publicKeyBase64: value_mismatch (expected '<shaped-not-asserted>' i.e. a bare Base64 blob, got 'ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQC4/93PXh2z7Vovf8km9IFzlcz...')

Cause 2 - lightsail-key-pair-created-at-epoch-seconds#task#1, CreateKeyPair, expected 200 / actual 200:
  $.keyPair.supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/42bcba2e-e72d-783b-62eb-2ed79281449b')
  $.publicKeyBase64: value_mismatch (expected '<shaped-not-asserted>', got 'ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQDRykuSg6A26o9xkw+Gah19...')

Cause 3 - lightsail-key-pair-created-at-epoch-seconds#task#3, GetKeyPairs, expected 200 / actual 200:
  $.keyPairs[name="sim2real-probe-lskp-2c5ae0cd"].fingerprint: value_mismatch (expected '<shaped-not-asserted>', got '55:9c:c1:f9:da:d3:85:7d:ee:4c:12:ce:15:1d:ca:16')
  $.keyPairs[name="sim2real-probe-lskp-2c5ae0cd"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/42bcba2e-e72d-783b-62eb-2ed79281449b')

Cause 4 - lightsail-disk-created-at-epoch-seconds#task#4, GetDisks, expected 200 / actual 200:
  $.disks[name="sim2real-probe-lsdk-796cc5a1"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/9a239073-cd4a-5ebc-9f09-b484cd828e9d')

Cause 5 - lightsail-disk-and-snapshot-listing-lifecycle#task#7, GetDiskSnapshots, expected 200 / actual 200:
  $.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/220b34c9-..."].location.availabilityZone: value_mismatch (expected 'all', got 'us-west-2a')

The account id, uuids, key blobs, resource names and the concrete region/zone above are per-run values that fill the template; the requirements are the member RENDERINGS: publicKeyBase64 and fingerprint as modeled Base64 (no 'ssh-rsa ' prefix, no colon-hex), supportCode as an AWS-issued opaque code rather than '<account>/<uuid>', and DiskSnapshot.location.availabilityZone as the regional scope 'all' rather than the source disk's zone.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a Lightsail client at it.
2. CreateKeyPair with a fresh keyPairName -> inspect $.publicKeyBase64 (OpenSSH 'ssh-rsa ...' rendering instead of a bare Base64 blob) and $.keyPair.supportCode ('<account>/<uuid>').
3. GetKeyPairs -> inspect keyPairs[].fingerprint (colon-separated hex instead of Base64) and keyPairs[].supportCode.
4. CreateDisk in a zone, then GetDisks -> inspect disks[].supportCode.
5. CreateDiskSnapshot from that disk, then GetDiskSnapshots -> inspect diskSnapshots[].location.availabilityZone: the source disk's zone is reported instead of the regional scope 'all'.
6. Equivalently, replay fixtures lightsail-catalog-and-operations-lifecycle (setup#1), lightsail-key-pair-created-at-epoch-seconds (task#1, task#3), lightsail-disk-created-at-epoch-seconds (task#4) and lightsail-disk-and-snapshot-listing-lifecycle (task#7).
