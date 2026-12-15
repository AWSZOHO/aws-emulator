Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudfront__iam__lambda__route53__s3.cloudfront-alternate-domain-serves-its-acm-certificate-and-signed-content
Issue-Key: acm__cloudfront__iam__lambda__route53__s3.cloudfront-alternate-domain-serves-its-acm-certificate-and-signed-content|run#38|AssertionError|assert records and all(r[0] == name.lower() and r[1] == qtype for r in records), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3
Issue-Commit: 65ddd3b81b2316b1f6bcb0ff601bd45b69e46ae9

# acm__cloudfront__iam__lambda__route53__s3: an alias rrset to a CloudFront distribution is answered NOERROR/authoritative with an empty answer section, so the alternate domain name resolves to no address

> _Note: this issue was identified against the code base at commit `65ddd3b81b2316b1f6bcb0ff601bd45b69e46ae9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets (alias to a CloudFront distribution)

## Description
Cause 1 of 1: a Route 53 A/AAAA ALIAS rrset whose AliasTarget is a CloudFront distribution is answered by the zone's own name servers with rcode NOERROR and the authoritative-answer bit set, but with zero records in the answer section.

AWS: recorded behavior only for the DNS wire — Route 53 resolves an alias at query time and answers the query under the aliased name itself with records of the queried type (A for an A alias, AAAA for an AAAA alias when the distribution has IsIPV6Enabled true), never with a CNAME. The owner name of each returned record is the aliased name, and the type equals the queried type.
Emulator: each delegated name server answers the alias query over TCP with rcode 0 and aa set — the earlier "never answer a DNS query over TCP" defect (20261117T134237Z-acm-cloudfront-iam-lambda-route53-s3-a-route-53-public-hosted-zone-s-delegated.md) no longer reproduces at that level — but the answer section is empty: the check observed `[]` for the type-28 (AAAA) query on the aliased name while the distribution was created with IsIPV6Enabled: True and the alias rrsets (A and AAAA) had reached INSYNC.
Why: the alternate domain name of the distribution resolves to no address at all. Any client that resolves the aliased name — browsers, SDKs, the TLS handshake against the ACM certificate issued for that name, and the signed-content fetch the rest of the check performs — cannot reach the distribution, even though the control plane reports the alias created and INSYNC.
Fix: the alias-resolution path of the Route 53 authoritative answer builder — materialise the AliasTarget (a CloudFront distribution's addresses) into records of the queried type owned by the aliased name, for both A and AAAA.
Traces: failure raised at the per-(server,qtype) assertion over `_ask_authoritative(...)` for the aliased name, after the preceding rcode/aa assertion passed.

## Evidence
Expected: every name server of the zone answers each of A and AAAA for the aliased name with at least one record whose owner name is the aliased name (lower-cased) and whose type equals the queried type — never a CNAME.
Actual ([mismatch]):
  assert records and all(r[0] == name.lower() and r[1] == qtype for r in records)
  AssertionError: an alias to a distribution is answered as type 28 records under the aliased name, never a CNAME; <ns-host> answered []
The preceding assertion (rcode == 0 and authoritative) passed, so the server answered authoritatively with an empty answer section. The distribution config under test sets IsIPV6Enabled: True and Aliases.Items == [the alternate domain name], and both the A and AAAA alias ChangeResourceRecordSets calls reached INSYNC.

## Steps to Reproduce
1. Create a public hosted zone; request and validate an ACM certificate for a name in it.
2. CreateDistribution with Aliases = [that name], IsIPV6Enabled: True and the ACM certificate as ViewerCertificate; wait for Deployed.
3. ChangeResourceRecordSets CREATE two alias rrsets for that name, Type A and Type AAAA, with AliasTarget {HostedZoneId: Z2FDTNDATAQYW2, DNSName: <distribution domain>, EvaluateTargetHealth: false}; wait INSYNC.
4. Query each of the zone's delegated name servers over TCP for the name, types A (1) and AAAA (28): AWS returns address records owned by the queried name; the emulator returns NOERROR + aa with an empty answer section.
