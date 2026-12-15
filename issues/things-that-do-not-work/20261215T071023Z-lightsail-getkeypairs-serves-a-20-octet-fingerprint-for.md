Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-imported-key-pair-listed-then-gone
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-imported-key-pair-listed-then-gone
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[arn="arn:aws:lightsail:us-west-2:000000000000:KeyPair/838e456e-7c4a-1da0-8c94-a6392e02a95d"].fingerprint
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: b1a849246e19c444107b6d0736b2ec67d7c1f5da

# lightsail GetKeyPairs serves a 20-octet fingerprint for an imported key pair

> _Note: this issue was identified against the code base at commit `b1a849246e19c444107b6d0736b2ec67d7c1f5da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetKeyPairs

## Description
1 net-new cause. GetKeyPairs lists an IMPORTED key pair with a fingerprint that is not the fingerprint of the public key that was imported: it has 20 colon-separated hex octets instead of the 16 AWS reports, so it is a different digest of (or over) the key material entirely.

Cause 1 of 1: GetKeyPairs after ImportKeyPair (lightsail-imported-key-pair-listed-then-gone, task#3).
AWS: Smithy KeyPair.fingerprint, target Base64, documented as 'The RSA fingerprint of the key pair'; ImportKeyPair takes publicKeyBase64 (required, target Base64) and the key pair's fingerprint is then a deterministic function of the imported public key - AWS reports it as an MD5 digest of the public key rendered as 16 lower-case hex octets joined by ':' (the shape the recording fixes: 16 octets, e.g. 'db:60:74:6e:ac:be:62:f7:c6:05:19:52:49:d6:00:83' for the fixture's imported key). The digest itself is not a per-run value - the same imported public key always yields the same fingerprint, which is the whole point of the member.
Emulator: the listed key pair carries a 20-octet colon-hex digest ('1d:dd:ee:7c:d9:83:01:91:d2:d7:40:d6:cc:e9:a4:ad:39:65:18:99' in this replay), i.e. a 160-bit (SHA-1 length) digest rather than AWS's 128-bit MD5 over the imported public key, and it is the same constant for every fixture that imports this key, so it is not computed the way AWS computes it.
Why: a client that verifies key identity by comparing the fingerprint Lightsail reports against the fingerprint it computes locally from the public key it holds (ssh-keygen -E md5 / the 16-octet form the console and the EC2/Lightsail docs show) never matches, so an imported key can neither be recognised nor de-duplicated; a client that parses or stores the fingerprint in a fixed-width 16-octet field also fails on the longer value.
Emulator status/code: HTTP 200 vs 200 - the status, error code and message do not diverge; only the fingerprint member's value does.
Fix: the key-pair record written by the ImportKeyPair handler in the lightsail service's state module must store the fingerprint computed as AWS computes it over the imported publicKeyBase64 material (16-octet MD5 colon-hex), and the GetKeyPairs list projection must serve that stored value.
Related: 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md covers the fingerprint/supportCode of a key pair CREATED by CreateKeyPair (fixture lightsail-key-pair-created-at-epoch-seconds) and the GetKeyPair read of the imported one; it does NOT carry this replay key, so the imported-key-pair GetKeyPairs listing is net-new here and must be closed in addition to that issue.
Traces: lightsail-imported-key-pair-listed-then-gone#task#3.

## Evidence
Replay of lightsail-imported-key-pair-listed-then-gone step task#3 (GetKeyPairs), HTTP 200 expected and 200 received; body mismatch:
  $.keyPairs[arn="arn:aws:lightsail:us-west-2:000000000000:KeyPair/838e456e-7c4a-1da0-8c94-a6392e02a95d"].fingerprint: value_mismatch - expected 'db:60:74:6e:ac:be:62:f7:c6:05:19:52:49:d6:00:83' (16 octets, the MD5 of the public key the fixture imported), got '1d:dd:ee:7c:d9:83:01:91:d2:d7:40:d6:cc:e9:a4:ad:39:65:18:99' (20 octets).
The divergence cluster (divergence_key lightsail|GetKeyPairs|status=200->200|keys=$.keyPairs[arn=...].fingerprint) has no owning issue and no stub. The ARN in the selector and the account id are per-run values; the requirement is that fingerprint be the 16-octet MD5 colon-hex digest of the imported public key, which is fixed for a given imported key.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. ImportKeyPair with a keyPairName and a publicKeyBase64 holding a known RSA public key (the fixture lightsail-imported-key-pair-listed-then-gone does exactly this in its setup).
3. Call GetKeyPairs and read the imported key pair's fingerprint.
4. Compare it with the MD5 fingerprint of the same public key (`ssh-keygen -l -E md5 -f key.pub`, 16 colon-separated hex octets): the emulator returns a 20-octet digest instead, so the values never match.
5. Or replay fixture lightsail-imported-key-pair-listed-then-gone, step task#3.
