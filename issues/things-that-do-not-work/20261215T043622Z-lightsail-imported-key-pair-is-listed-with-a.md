Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-imported-key-pair-listed-then-gone
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-imported-key-pair-listed-then-gone
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[arn="arn:aws:lightsail:us-west-2:000000000000:KeyPair/fa8d7f57-f9f5-da1d-7783-64959f6a5ceb"].fingerprint
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 26fd861b1dee283b2ea257bd1bd4c1b10781e598

# lightsail imported key pair is listed with a 20-octet digest instead of AWS's 16-octet MD5 RSA fingerprint

> _Note: this issue was identified against the code base at commit `26fd861b1dee283b2ea257bd1bd4c1b10781e598`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetKeyPairs

## Description
1 net-new wire cause, service=lightsail, an HTTP 200 vs 200 body divergence. A fixer must close the 1 cause below before submitting.

Cause 1 of 1: GetKeyPairs reports a key pair imported through ImportKeyPair with a fingerprint computed with the wrong digest, so the value has 20 octets where AWS publishes 16 (fixture lightsail-imported-key-pair-listed-then-gone, step task#3).

AWS: Smithy (services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json) models KeyPair.fingerprint as a string documented "The RSA fingerprint of the key pair"; ImportKeyPair.publicKeyBase64 is documented "A base64-encoded public key of the ssh-rsa type". The model does not state the digest, so for the digest itself this is recorded behavior only: for a pair whose public half the caller IMPORTED, the recording shows AWS reporting the fingerprint as a colon-separated lowercase hex digest of exactly SIXTEEN octets ('xx:' repeated 15 times followed by 'xx'), i.e. the MD5 digest of the DER-encoded public key the request carried — the same form ssh-keygen prints for an imported RSA public key. The value is fully determined by the public key bytes in the request, so it is reproducible, not a per-run value: the recording's literal 'db:60:74:6e:ac:be:62:f7:c6:05:19:52:49:d6:00:83' is that fixture's key material filling the template, while the 16-octet count and the colon-hex-of-the-public-key rule are the requirement.

Emulator: the listed key pair carries a colon-separated hex digest of TWENTY octets (this run: '1d:dd:ee:7c:d9:83:01:91:d2:d7:40:d6:cc:e9:a4:ad:39:65:18:99'), i.e. a different (longer) digest over the key material, because ImportKeyPair stores whatever crate::state::imported_public_key_fingerprint returns for the submitted key and GetKeyPairs serves that stored value verbatim. The step is HTTP 200 vs 200 with no diverging status, error code or error message; only the member value is wrong.

Why: a client that verifies key identity compares the fingerprint Lightsail reports with the fingerprint it computes locally from the public key it holds (ssh-keygen -l -E md5, or the MD5 of the DER public key). The comparison can never match: the lengths differ, so the client concludes the account holds a different key than the one it imported. Tooling that parses the field into a fixed 16-byte identifier, keys inventory on it, or renders it next to a locally computed value is wrong for every imported pair.

Fix: the key-pair fingerprint helper the import path calls (crate::state::imported_public_key_fingerprint, invoked from the ImportKeyPair handler before the record is inserted) must compute the MD5 digest of the DER-encoded public key and render it as 16 colon-separated lowercase hex octets; the stored StoredKeyPair.fingerprint it writes is what every key-pair read projection then serves unchanged.

Traces: lightsail-imported-key-pair-listed-then-gone#task#3. The record is written at services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/import_key_pair.rs:189-231 and projected by services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/get_key_pairs.rs.

Already-open issues that look similar but do NOT carry this replay key, so none of them gates this step: 20261211T140207Z-lightsail-disk-snapshot-zone-supportcode-and-key-pair.md and 20261214T175506Z-lightsail-createkeypair-publishes-openssh-format-key-material-while.md both discuss key-pair fingerprints, but for pairs the service MINTS (where the fixture asserts only the member's shape); this replay reports the imported-key-pair cluster as unowned (owned_by empty, stub_path empty), and the requirement here is a concrete, key-derived 16-octet MD5 value for the IMPORT path, which neither issue's replay keys exercise.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: 71 fixtures replayed, 561 steps, 473 passed, 88 mismatched, 0 errored, 0 blocked, score 84.3%, emulator_up true ("/__admin/health answered 200 and the :46523 data listener accepts"), bootstrap_signal false. 67 divergence clusters, every one service=lightsail; 66 are reported owned by open issues or filed as stubs. The cluster below is the only net-new one (owned_by empty, stub_path empty).

1. GetKeyPairs — lightsail-imported-key-pair-listed-then-gone#task#3, expected 200 / actual 200, verdict mismatch, affected_count 1. Detail verbatim: "$.keyPairs[arn=\"arn:aws:lightsail:us-west-2:000000000000:KeyPair/fa8d7f57-f9f5-da1d-7783-64959f6a5ceb\"].fingerprint: value_mismatch (expected 'db:60:74:6e:ac:be:62:f7:c6:05:19:52:49:d6:00:83', got '1d:dd:ee:7c:d9:83:01:91:d2:d7:40:d6:cc:e9:a4:ad:39:65:18:99')".

Expected: 16 colon-separated hex octets (MD5 of the imported DER public key). Actual: 20 colon-separated hex octets (a longer digest over the same material). The ARN in the assertion path and the uuid it embeds are that run's generated values; the fingerprint itself is derived only from the public key bytes the fixture submits, so it is reproducible across runs. No diverging HTTP status, error code or error message was reported for this operation in this sweep.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at its data listener (the sweep's health probe answered 200).
2. Replay corpus simparity-wire-aws-v1 and inspect step task#3 of fixture lightsail-imported-key-pair-listed-then-gone.
3. By hand: take any ssh-rsa public key, base64-encode its wire form and call ImportKeyPair with keyPairName=<name> and publicKeyBase64=<that value>; the call answers 200 with an operation record.
4. Call GetKeyPairs (or GetKeyPair for that name) and read keyPairs[].fingerprint: the emulator returns 20 colon-separated hex octets.
5. Compute the MD5 digest of the DER-encoded public key you imported (e.g. ssh-keygen -l -E md5 -f <pubkey>, dropping the 'MD5:' prefix) — AWS reports exactly that 16-octet colon-hex value, which never matches the emulator's 20-octet value.
