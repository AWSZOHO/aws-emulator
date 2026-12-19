Issue-Source: trace-sweep-divergence
Issue-Trace: transfer-catalog-describe-security-policy
Issue-Step: task#16
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transfer-catalog-describe-security-policy
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|DescribeSecurityPolicy|2xx->2xx|$.SecurityPolicy.Protocols[*]
Issue-Key: transfer|DescribeSecurityPolicy|2xx->2xx|$.SecurityPolicy.TlsCiphers
Issue-Related: 20261217T080556Z-transfer-describesecuritypolicy-ssh-algorithm-lists-diverge-from-the-aws.md
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: e2340b522d52ec248df99f027c0cb52c793289aa

# DescribeSecurityPolicy omits FTPS from Protocols and drops TlsCiphers entirely

> _Note: this issue was identified against the code base at commit `e2340b522d52ec248df99f027c0cb52c793289aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSecurityPolicy

## Description
For the policies that AWS publishes as covering both SFTP and FTPS, the emulator reports a Protocols list with only one entry and no TlsCiphers member at all, so the response says the policy does not apply to FTPS. This is the same catalog defect as the SSH- and TLS-list bundles but a distinct symptom: the member is absent rather than mis-populated. 3 causes.

Smithy: DescribeSecurityPolicy.SecurityPolicyName @required, @length min 0 max 100, @pattern ^Transfer[A-Za-z0-9]*SecurityPolicy-[A-Za-z0-9-]+$; output SecurityPolicy -> DescribedSecurityPolicy with members Protocols and TlsCiphers. The model does not fix which policies carry FTPS; that is recorded behavior only, from the recorded 200 responses.

Cause 1 of 3 (task#16):
  AWS: recorded behavior only — Protocols[1]='FTPS' and TlsCiphers is present with the eight ECDHE_ECDSA/ECDHE_RSA AES_128/AES_256 GCM and CBC suites. The SSH lists lead with 'curve25519-sha256'/'curve25519-sha256@libssh.org'/'diffie-hellman-group16-sha512', SshCiphers[2]='aes256-ctr', SshMacs[2]/[3]='hmac-sha2-512'/'hmac-sha2-256'.
  Emulator: Protocols has no second entry, TlsCiphers is missing from the response entirely, SshKexs lead with the OQS hybrid 'ecdh-nistp384-kyber-768r3-sha384-d00@openquantumsafe.org' and 'ecdh-nistp256-kyber-512r3-sha256-d00@openquantumsafe.org' followed by the ecdh-sha2-nistp* triple, SshCiphers[2]='aes128-ctr', and SshMacs carries 'umac-128-etm@openssh.com' with no third entry.
  Why: a client picking a security policy for an FTPS-enabled server filters the catalog on Protocols containing 'FTPS' and on a non-empty TlsCiphers; this policy is filtered out, so the client either picks a different policy or reports that no FTPS policy exists.
  Fix: the DescribeSecurityPolicy catalog/reference data behind the operation's handler — Protocols and TlsCiphers must be populated per published policy, not defaulted to the SFTP-only shape.
  Traces: transfer-catalog-describe-security-policy#task#16.

Cause 2 of 3 (task#17):
  AWS: recorded behavior only — Protocols[1]='FTPS', TlsCiphers present with the same eight suites, SshKexs[0]/[1]='ecdh-sha2-nistp256'/'ecdh-sha2-nistp384' and [6]='diffie-hellman-group14-sha256'.
  Emulator: Protocols[1] absent, TlsCiphers absent, SshKexs[0]/[1] are the two openquantumsafe.org hybrids and [6] is 'diffie-hellman-group16-sha512'.
  Why: as cause 1 — and the kexes also advertise experimental OQS algorithms the policy does not publish.
  Fix: same catalog/reference data.
  Traces: transfer-catalog-describe-security-policy#task#17.

Cause 3 of 3 (task#20):
  AWS: recorded behavior only — Protocols[1]='FTPS', TlsCiphers present with the same eight suites, SshCiphers[0]='aes128-gcm@openssh.com' followed by 'aes128-ctr', 'aes256-ctr', 'aes192-ctr', and a two-entry SshMacs list.
  Emulator: Protocols[1] absent, TlsCiphers absent, SshCiphers[0]='chacha20-poly1305@openssh.com' with the three CTR ciphers dropped, and an extra 'umac-128-etm@openssh.com' appended to SshMacs.
  Why: as cause 1.
  Fix: same catalog/reference data.
  Traces: transfer-catalog-describe-security-policy#task#20.

## Evidence
All three steps return HTTP 200. Representative (task#16): $.SecurityPolicy.Protocols[1] expected 'FTPS', got None; $.SecurityPolicy.TlsCiphers expected ['TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256','TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256','TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256','TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256','TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384','TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384','TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384','TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384'], got None; $.SecurityPolicy.SshKexs[0] expected 'curve25519-sha256', got 'ecdh-nistp384-kyber-768r3-sha384-d00@openquantumsafe.org'; SshCiphers[2] expected 'aes256-ctr', got 'aes128-ctr'. task#17 and task#20 show the same Protocols[1]=None and TlsCiphers=None.

## Steps to Reproduce
Replay fixture transfer-catalog-describe-security-policy and compare steps task#16, task#17 and task#20. Each calls DescribeSecurityPolicy for a policy whose recorded 200 lists Protocols ['SFTP','FTPS'] and a populated TlsCiphers; check whether the emulator's response contains the second protocol and the TlsCiphers member.
