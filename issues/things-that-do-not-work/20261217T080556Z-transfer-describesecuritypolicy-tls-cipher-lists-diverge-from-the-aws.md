Issue-Source: trace-sweep-divergence
Issue-Trace: transfer-catalog-describe-security-policy
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transfer-catalog-describe-security-policy
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|DescribeSecurityPolicy|2xx->2xx|$.SecurityPolicy.TlsCiphers[*]
Issue-Related: 20261217T080556Z-transfer-describesecuritypolicy-ssh-algorithm-lists-diverge-from-the-aws.md
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: e2340b522d52ec248df99f027c0cb52c793289aa

# DescribeSecurityPolicy TLS cipher lists diverge from the AWS policy catalog

> _Note: this issue was identified against the code base at commit `e2340b522d52ec248df99f027c0cb52c793289aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSecurityPolicy

## Description
Same read-only catalog as the SSH-list bundle, different list: for every policy that publishes TlsCiphers, the emulator returns a short generic TLS cipher list instead of the list AWS publishes for that policy name. The published list pairs each suite in both an ECDSA and an RSA variant and in both GCM and CBC form; the emulator serves only part of it and stops short, so the CBC_SHA256/CBC_SHA384 suites and the TLS_RSA_* suites are missing from every policy. 9 causes.

Smithy: DescribeSecurityPolicy.SecurityPolicyName @required, @length min 0 max 100, @pattern ^Transfer[A-Za-z0-9]*SecurityPolicy-[A-Za-z0-9-]+$; output SecurityPolicy -> DescribedSecurityPolicy.TlsCiphers. The model fixes the shape only; per-policy contents are recorded behavior only, read from the recorded 200 responses.

Cause 1 of 9 (task#4): AWS returns a 10-entry TlsCiphers list beginning 'TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256' and including 'TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256', 'TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384', 'TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384', 'TLS_RSA_WITH_AES_128_CBC_SHA256' and 'TLS_RSA_WITH_AES_256_CBC_SHA256'. Emulator: returns only RSA-ECDHE suites ('TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256', 'TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256', 'TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA', 'TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA') and nothing at indices 6, 8 and 9. Why: a client that reads a policy to pick an FTPS cipher, or to assert an ECDSA certificate will negotiate, is told no ECDSA suite is permitted. Fix: the DescribeSecurityPolicy catalog/reference data behind the operation's handler. Traces: transfer-catalog-describe-security-policy#task#4.

Cause 2 of 9 (task#5): AWS returns SshKexs[3]='diffie-hellman-group-exchange-sha256', [4]='diffie-hellman-group16-sha512', [6]='diffie-hellman-group14-sha256' and TlsCiphers[2]/[3]='TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256'/'TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256' plus the two CBC_SHA384 suites at [6]/[7]. Emulator: curve25519 kexes at [3]/[4], no entry at SshKexs[6], the GCM suites at TlsCiphers[2]/[3] and nothing at [6]/[7]. Why/Fix: as cause 1. Traces: transfer-catalog-describe-security-policy#task#5.

Cause 3 of 9 (task#6): AWS returns SshCiphers[2]='aes256-ctr', SshKexs led by the curve25519 pair and 'diffie-hellman-group16-sha512', SshMacs[2]='hmac-sha2-512' with no sixth entry, and the CBC_SHA256/CBC_SHA384 TLS suites. Emulator: 'aes128-ctr', the ecdh-sha2-nistp* triple, 'umac-128-etm@openssh.com' and an appended 'umac-128@openssh.com', and the GCM-only TLS list. Why/Fix: as cause 1. Traces: transfer-catalog-describe-security-policy#task#6.

Cause 4 of 9 (task#10, also task#15): AWS leads SshKexs with the ML-KEM hybrids 'mlkem768x25519-sha256', 'mlkem768nistp256-sha256', 'mlkem1024nistp384-sha384' and leads TlsCiphers with the ECDHE_ECDSA/ECDHE_RSA AES_128_GCM pair, including the CBC_SHA256 and CBC_SHA384 suites. Emulator: the ecdh-sha2-nistp* triple for the kexes, and leads TlsCiphers with the TLS 1.3 suites 'TLS_AES_128_GCM_SHA256'/'TLS_AES_256_GCM_SHA384', omitting the CBC suites entirely. Why: both the post-quantum kexes and the policy's TLS 1.2 suite list are misreported. Fix: as cause 1. Traces: transfer-catalog-describe-security-policy#task#10.

Cause 5 of 9 (task#11): AWS returns SshKexs[6]='diffie-hellman-group14-sha256' and the CBC_SHA256/CBC_SHA384 TLS suites at [2]/[3]/[6]/[7]. Emulator: no SshKexs[6] at all, GCM suites at [2]/[3] and nothing at [6]/[7]. Why/Fix: as cause 1. Traces: transfer-catalog-describe-security-policy#task#11.

Cause 6 of 9 (task#12): AWS returns SshCiphers[2]='aes256-ctr', SshKexs led by 'diffie-hellman-group16-sha512'/'diffie-hellman-group18-sha512'/'diffie-hellman-group-exchange-sha256', a two-entry SshMacs list, and TlsCiphers led by the ECDHE_ECDSA/ECDHE_RSA AES_128_GCM pair with the CBC suites present. Emulator: 'aes128-ctr', the ecdh-sha2-nistp* triple, two extra MACs appended, and TlsCiphers led by 'TLS_AES_128_GCM_SHA256'/'TLS_AES_256_GCM_SHA384' with no CBC suites. Why/Fix: as cause 1. Traces: transfer-catalog-describe-security-policy#task#12.

Cause 7 of 9 (task#13, also task#14): AWS returns TlsCiphers led by 'TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256'/'TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256' with the CBC_SHA256 pair at [2]/[3] and the CBC_SHA384 pair at [6]/[7]. Emulator: leads with the TLS 1.3 suites 'TLS_AES_128_GCM_SHA256'/'TLS_AES_256_GCM_SHA384' and omits all four CBC suites. Why/Fix: as cause 1. Traces: transfer-catalog-describe-security-policy#task#13.

Cause 8 of 9 (task#18): AWS returns a 10-entry SshKexs ending 'diffie-hellman-group14-sha256', 'diffie-hellman-group14-sha1', a 10-entry SshMacs including 'hmac-sha1-etm@openssh.com', 'umac-64-etm@openssh.com', 'umac-128@openssh.com', 'umac-64@openssh.com' and 'hmac-sha1', and a 10-entry TlsCiphers including the two TLS_RSA_WITH_AES_*_CBC_SHA256 suites. Emulator: truncates all three lists — nothing at SshKexs[8]/[9], only three SshMacs, and no TlsCiphers past index 5. Why: this legacy-compatibility policy is the one clients choose precisely for the SHA-1 and TLS_RSA suites, and the emulator reports none of them. Fix: as cause 1. Traces: transfer-catalog-describe-security-policy#task#18.

Cause 9 of 9 (task#19): AWS returns SshKexs[3]='diffie-hellman-group18-sha512', [4]='diffie-hellman-group16-sha512', [6]='diffie-hellman-group14-sha256', SshMacs[2]/[3]/[5]='hmac-sha2-256'/'hmac-sha2-512'/'umac-128@openssh.com', and the CBC_SHA256/CBC_SHA384 TLS suites. Emulator: curve25519 kexes at [3]/[4], no [6], 'umac-128-etm@openssh.com' alone at SshMacs[2] with [3]/[5] absent, and the GCM-only TLS list. Why/Fix: as cause 1. Traces: transfer-catalog-describe-security-policy#task#19.

## Evidence
Every step returns HTTP 200 with a correctly shaped DescribedSecurityPolicy and wrong list contents. Representative (task#4): $.SecurityPolicy.TlsCiphers[0] expected 'TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256', got 'TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256'; [2] expected 'TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256', got 'TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256'; [4] expected 'TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384', got 'TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA'; [6] expected 'TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384', got None; [8] expected 'TLS_RSA_WITH_AES_128_CBC_SHA256', got None; [9] expected 'TLS_RSA_WITH_AES_256_CBC_SHA256', got None. task#13: TlsCiphers[0]/[1] expected 'TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256'/'TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256', got 'TLS_AES_128_GCM_SHA256'/'TLS_AES_256_GCM_SHA384'. task#18: TlsCiphers[6]..[9] all expected and all got None. The emulator serves the same short TLS list for every policy, which is the shared fault.

## Steps to Reproduce
Replay fixture transfer-catalog-describe-security-policy and compare steps task#4, task#5, task#6, task#10, task#11, task#12, task#13, task#18 and task#19. Each requests DescribeSecurityPolicy for a different SecurityPolicyName and compares $.SecurityPolicy.TlsCiphers (and the SSH lists) against that policy's recorded 200 response.
