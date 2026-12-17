Issue-Source: trace-sweep-divergence
Issue-Trace: transfer-catalog-describe-security-policy
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transfer-catalog-describe-security-policy
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|DescribeSecurityPolicy|2xx->2xx|$.SecurityPolicy.SshHostKeyAlgorithms[*]
Issue-Key: transfer|DescribeSecurityPolicy|2xx->2xx|$.SecurityPolicy.SshKexs[*]
Issue-Key: transfer|DescribeSecurityPolicy|2xx->2xx|$.SecurityPolicy.SshMacs[*]
Issue-Key: transfer|DescribeSecurityPolicy|2xx->2xx|$.SecurityPolicy.SshCiphers[*]
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: e2340b522d52ec248df99f027c0cb52c793289aa

# DescribeSecurityPolicy SSH algorithm lists diverge from the AWS policy catalog

> _Note: this issue was identified against the code base at commit `e2340b522d52ec248df99f027c0cb52c793289aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSecurityPolicy

## Description
DescribeSecurityPolicy is a read-only catalog lookup: for a given SecurityPolicyName AWS returns the FIXED algorithm lists that AWS Transfer publishes for that named policy, in the published order. The emulator's catalog returns a single generic SSH algorithm set regardless of which policy was asked for, so SshKexs / SshCiphers / SshMacs / SshHostKeyAlgorithms are wrong for most policy names. 5 causes, all in the SSH-side lists of the catalog.

Smithy: DescribeSecurityPolicy.SecurityPolicyName @required, @length min 0 max 100, @pattern ^Transfer[A-Za-z0-9]*SecurityPolicy-[A-Za-z0-9-]+$; output SecurityPolicy -> DescribedSecurityPolicy (SshKexs, SshCiphers, SshMacs, SshHostKeyAlgorithms, Protocols, TlsCiphers). The model fixes the shape, not the contents; the per-policy contents are recorded behavior only, taken from the fixture's recorded 200 responses.

Cause 1 of 5: SshHostKeyAlgorithms / SshKexs / SshMacs wrong for the policy named in task#1.
  AWS: recorded behavior only — the recorded 200 lists SshHostKeyAlgorithms[5]='ssh-rsa', SshKexs leading with 'curve25519-sha256', 'curve25519-sha256@libssh.org', 'diffie-hellman-group16-sha512' and including 'diffie-hellman-group14-sha1', and SshMacs including 'hmac-sha1' and 'hmac-sha1-96'.
  Emulator: serves a generic set instead — 'ssh-ed25519' where 'ssh-rsa' is expected, SshKexs beginning 'ecdh-sha2-nistp256'/'ecdh-sha2-nistp384'/'ecdh-sha2-nistp521', SshMacs carrying 'hmac-sha2-512'/'umac-128@openssh.com'/'umac-128-etm@openssh.com' in place of the legacy SHA-1 MACs.
  Why: a client that reads a policy to decide whether a legacy SSH client can connect, or to assert a policy forbids SHA-1, reads the wrong answer and either admits or refuses the wrong clients.
  Fix: the DescribeSecurityPolicy catalog/reference data that backs the operation's handler — one fixed algorithm list per published policy name, not one shared default.
  Traces: transfer-catalog-describe-security-policy#task#1.

Cause 2 of 5: SshCiphers plus all three SSH lists wrong for the policy named in task#2.
  AWS: recorded behavior only — SshCiphers[2]='aes256-ctr', SshHostKeyAlgorithms has exactly 5 entries (no index 5 or 6), SshKexs lead with the curve25519 pair, SshMacs has exactly 5 entries.
  Emulator: returns 'aes128-ctr' at SshCiphers[2], appends 'ssh-ed25519' and 'ssh-rsa' past the end of SshHostKeyAlgorithms, leads SshKexs with the ecdh-sha2-nistp* triple, and appends 'umac-128@openssh.com' past the end of SshMacs.
  Why: the response advertises algorithms the named policy does not permit, so a client validating its own negotiation set against the policy accepts a configuration AWS would reject.
  Fix: same catalog/reference data.
  Traces: transfer-catalog-describe-security-policy#task#2.

Cause 3 of 5: SshCiphers over-populated and SshHostKeyAlgorithms/SshMacs mis-ordered for the policy named in task#3.
  AWS: recorded behavior only — SshCiphers has exactly 2 entries, SshHostKeyAlgorithms[1]='rsa-sha2-256' and [2]='ecdsa-sha2-nistp256', SshKexs has exactly 3 entries, SshMacs[0]='hmac-sha2-512' and [1]='hmac-sha2-256'.
  Emulator: appends 'aes128-ctr'/'aes256-ctr'/'aes192-ctr' to SshCiphers, substitutes the ecdsa-sha2-nistp384/521 pair into SshHostKeyAlgorithms, appends three diffie-hellman kexes, and returns the etm@openssh.com MAC variants at SshMacs[0]/[1].
  Why: as above — the advertised policy is broader than the real one, so policy-driven client configuration is wrong.
  Fix: same catalog/reference data.
  Traces: transfer-catalog-describe-security-policy#task#3.

Cause 4 of 5: SSH lists wrong for the policy named in task#7, which publishes a two-entry SshMacs list.
  AWS: recorded behavior only — SshCiphers[2]='aes256-ctr', SshKexs lead with the curve25519 pair and 'diffie-hellman-group16-sha512', and SshMacs has exactly 2 entries (nothing at indices 2..5).
  Emulator: 'aes128-ctr' at SshCiphers[2], the ecdh-sha2-nistp* triple leading SshKexs, and four extra MACs appended ('umac-128-etm@openssh.com', 'hmac-sha2-256', 'hmac-sha2-512', 'umac-128@openssh.com').
  Why: a restrictive policy is reported as permissive; a client asserting the policy's MAC set sees four algorithms that are not in it.
  Fix: same catalog/reference data.
  Traces: transfer-catalog-describe-security-policy#task#7.

Cause 5 of 5: the post-quantum policy's SshKexs are not served at all (task#9).
  AWS: recorded behavior only — the recorded 200 leads SshKexs with the ML-KEM hybrid key exchanges 'mlkem768x25519-sha256', 'mlkem768nistp256-sha256', 'mlkem1024nistp384-sha384'.
  Emulator: returns 'ecdh-sha2-nistp256', 'ecdh-sha2-nistp384', 'ecdh-sha2-nistp521' in those three positions — the generic default — so the policy's defining post-quantum algorithms are absent.
  Why: a client that selects a post-quantum policy and verifies the ML-KEM kexes are offered concludes post-quantum key exchange is unavailable.
  Fix: same catalog/reference data.
  Traces: transfer-catalog-describe-security-policy#task#9.

## Evidence
All five steps return HTTP 200 with the right shape and the wrong contents. Representative (task#1): $.SecurityPolicy.SshHostKeyAlgorithms[5] expected 'ssh-rsa', got 'ssh-ed25519'; $.SecurityPolicy.SshKexs[0] expected 'curve25519-sha256', got 'ecdh-sha2-nistp256'; [1] expected 'curve25519-sha256@libssh.org', got 'ecdh-sha2-nistp384'; [2] expected 'diffie-hellman-group16-sha512', got 'ecdh-sha2-nistp521'; SshKexs[5] expected 'diffie-hellman-group14-sha1'; $.SecurityPolicy.SshMacs[4] expected 'hmac-sha1', got 'hmac-sha2-512'; SshMacs[5] expected 'hmac-sha1-96', got 'umac-128@openssh.com'. task#9: SshKexs[0..2] expected 'mlkem768x25519-sha256'/'mlkem768nistp256-sha256'/'mlkem1024nistp384-sha384', got 'ecdh-sha2-nistp256'/'ecdh-sha2-nistp384'/'ecdh-sha2-nistp521'. Across every task the emulator answers with the SAME SSH lists, which is the shared fault.

## Steps to Reproduce
Replay fixture transfer-catalog-describe-security-policy against the emulator and compare steps task#1, task#2, task#3, task#7 and task#9. Each calls DescribeSecurityPolicy with a different SecurityPolicyName and compares the returned SshKexs/SshCiphers/SshMacs/SshHostKeyAlgorithms against the recorded 200 response for that policy.
