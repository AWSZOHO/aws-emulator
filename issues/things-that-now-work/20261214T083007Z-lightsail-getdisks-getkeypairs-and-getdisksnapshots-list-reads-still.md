Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-created-at-epoch-seconds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-created-at-epoch-seconds lightsail-key-pair-created-at-epoch-seconds lightsail-disk-and-snapshot-listing-lifecycle
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetDisks|2xx->2xx|$.disks[name="sim2real-probe-lsdk-1659026c"].supportCode
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-960729cb"].fingerprint
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-960729cb"].supportCode
Issue-Key: lightsail|GetDiskSnapshots|2xx->2xx|$.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/ad55ae48-427f-a768-835f-8793242f0725"].location.availabilityZone
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: f977163d69fc4e3610543b1959bc79295d370547

# lightsail GetDisks, GetKeyPairs and GetDiskSnapshots list reads still publish minted support codes, an MD5 fingerprint and a zonal snapshot location

> _Note: this issue was identified against the code base at commit `f977163d69fc4e3610543b1959bc79295d370547`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDisks

## Description
3 net-new causes sharing ONE fault: the lightsail LIST read projections serve member values the emulator mints locally instead of the values AWS publishes — an account/uuid 'support code', a colon-hex MD5 key fingerprint, and the source disk's Availability Zone on a snapshot whose location AWS reports as region-wide. These three replay keys are NOT carried by any open issue (the related open issues 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md, 20261211T102908Z-lightsail-read-projections-diverge-from-aws-empty-container.md, 20261211T140207Z-lightsail-disk-snapshot-zone-supportcode-and-key-pair.md, 20261211T181217Z-lightsail-list-read-projections-mint-off-shape-supportcode.md and 20261212T221239Z-lightsail-getdisksnapshots-getdisks-and-getkeypairs-serve-a-zonal.md key their list-read causes on per-run generated resource names and ARNs, so these clusters replay unowned), and the defect is still live in this checkout. A fixer must close all 3 causes below before submitting.

Cause 1 of 3: GetDisks (fixture lightsail-disk-created-at-epoch-seconds, step task#4).
AWS: a listed disk's supportCode is an opaque support-lookup code (Smithy: Disk.supportCode, string — 'The support code. Include this code in your email to support when you have questions about an instance or another resource in Lightsail. This code enables our support team to look up your Lightsail information'). The fixture asserts its SHAPE, not a literal value; it is not a composition of the caller's account id and the resource's own uuid.
Emulator: '<12-digit account id>/<resource uuid>' — the account id and the disk's own internal identifier joined by '/'.
Why: a client that stores, displays or parses the support code records a value in a form AWS never emits, and the resource's internal uuid leaks into a field that is supposed to be opaque and account-independent.
Fix: the support-code minting helper in the lightsail state module (shared by every resource record) and the GetDisks read projection that serves it.
Traces: lightsail-disk-created-at-epoch-seconds#task#4.

Cause 2 of 3: GetKeyPairs (fixture lightsail-key-pair-created-at-epoch-seconds, step task#3).
AWS: a listed key pair carries fingerprint, the RSA fingerprint of the key pair (Smithy: KeyPair.fingerprint, target Base64 — 'The RSA fingerprint of the key pair'), and supportCode in the opaque form described in cause 1. Both shapes are what the fixture asserts.
Emulator: fingerprint is a colon-separated hexadecimal MD5 digest (the 'aa:bb:cc:...' form), i.e. not the modelled Base64 value, and supportCode is again '<account id>/<resource uuid>'.
Why: a client that verifies key identity by comparing the reported fingerprint with the fingerprint it derives from the public key it holds never matches, so it cannot confirm which key the service holds; the support code is wrong as in cause 1.
Fix: the key-pair record written in state by CreateKeyPair/ImportKeyPair must store the fingerprint in the modelled Base64 form, and the GetKeyPairs projection must serve that plus the corrected support code.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#3.

Cause 3 of 3: GetDiskSnapshots (fixture lightsail-disk-and-snapshot-listing-lifecycle, step task#7).
AWS: recorded behavior only — a disk snapshot is a REGIONAL resource, so its location.availabilityZone is reported as 'all' rather than a single zone (Smithy: DiskSnapshot.location -> ResourceLocation{availabilityZone: string, regionName: RegionName}; the member's doc gives the zonal format but the recording fixes 'all' for snapshots).
Emulator: the snapshot's location.availabilityZone is the Availability Zone of the disk the snapshot was taken from (e.g. the single zone 'us-west-2a' of the source disk).
Why: a client that reads a snapshot's availabilityZone to decide where the snapshot can be restored concludes it is pinned to one zone, so it will not offer or attempt a restore into the region's other zones even though AWS allows it.
Fix: the GetDiskSnapshots read projection (and the snapshot record's location in state) must report the snapshot's location as region-wide instead of copying the source disk's zone.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7.

## Evidence
All three clusters are HTTP 200 vs 200 body mismatches.
1. GetDisks — lightsail-disk-created-at-epoch-seconds#task#4: $.disks[name="<created disk>"].supportCode: shape assertion failed; got '000000000000/0eaa36a6-24c5-1117-6a02-c66d31a2682a' (that run's account id and disk uuid).
2. GetKeyPairs — lightsail-key-pair-created-at-epoch-seconds#task#3: $.keyPairs[name="<created key pair>"].fingerprint: shape assertion failed, got 'd2:f2:ef:40:67:cd:00:ee:ea:96:5b:05:ca:91:66:90'; $.keyPairs[...].supportCode: got '000000000000/3782918f-a31c-bc6f-db1d-332b5c190513'.
3. GetDiskSnapshots — lightsail-disk-and-snapshot-listing-lifecycle#task#7: $.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/<snapshot uuid>"].location.availabilityZone: expected 'all', got 'us-west-2a'.
The account ids, resource names, uuids and the concrete zone are per-run values; the requirements are the opaque support-code shape, the Base64 RSA fingerprint and the region-wide snapshot location.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixture steps under Traces.
3. Or by hand: CreateDisk then GetDisks — supportCode reads '<account id>/<disk uuid>'. CreateKeyPair then GetKeyPairs — fingerprint is a colon-hex MD5 digest and supportCode has the same account/uuid form. CreateDiskSnapshot from a disk in one zone, then GetDiskSnapshots — the snapshot's location.availabilityZone is the source disk's zone instead of 'all'.
