Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__route53.alias-record-set-requires-a-cloudfront-net-target-name
Issue-Key: cloudfront__route53.alias-record-set-requires-a-cloudfront-net-target-name|run#13|AssertionError|assert listed[0]["AliasTarget"]["DNSName"] == f"{dist_domain}.", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 4868b925efb4e0f59f262398da043d2618017df2

# cloudfront__route53: a Route 53 alias record set stores the distribution's DomainName verbatim, so the alias target's DNSName is an authority plus a URL path rather than a DNS name

> _Note: this issue was identified against the code base at commit `4868b925efb4e0f59f262398da043d2618017df2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
Cause 1 of 1: the AliasTarget.DNSName stored for an alias record set pointing at a CloudFront distribution is not a DNS name — it is the distribution's published DomainName, which currently carries a URL path.
AWS: Smithy (CloudFront) — `Distribution.DomainName` is "The distribution's CloudFront domain name. For example: d111111abcdef8.cloudfront.net", a bare DNS host name. A Route 53 alias record set whose AliasTarget names a CloudFront distribution takes that domain name as its DNSName (with HostedZoneId Z2FDTNDATAQYW2), and ListResourceRecordSets reads the stored alias target back as that same name with a trailing dot — a fully qualified domain name. Route 53 validates the field as a DNS name: a value containing a path separator is not a name it will store.
Emulator: ListResourceRecordSets reads the alias target back as `<host>:<port>/_aws/cloudfront/<distribution-id-lowercased>.` — the distribution's DomainName, which the emulator publishes as an authority with `/_aws/cloudfront/<Id>` appended, lowercased and given a trailing dot. The check asserts only that the stored alias target equals the distribution's domain name plus a trailing dot, so the failure is that the value is not a DNS name at all; the host, port and id in the recorded value are per-run and are not the requirement.
Why: an alias record set is the supported way to put a custom domain in front of a distribution. A client that reads the record back to verify the binding, or that feeds the stored DNSName into a resolver, a TLS SNI name or a Host header, gets a string with an embedded path that is not resolvable and that Route 53 would never have accepted. The root is shared with the `cloudfront` finding on Distribution.DomainName, but it surfaces here as a stored Route 53 record, and Route 53's own DNS-name validation of AliasTarget.DNSName is separately missing.
Fix: the distribution domain-name derivation in the CloudFront state/resource model (publish an authority-only name), plus AliasTarget.DNSName validation in the Route 53 ChangeResourceRecordSets handler so a non-DNS-name alias target is refused rather than stored.
Traces: cloudfront__route53.alias-record-set-requires-a-cloudfront-net-target-name.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (cloudfront__route53 0/1, 1 failed; not marked ALREADY FILED and not OWNED).

  [mismatch] cloudfront__route53.alias-record-set-requires-a-cloudfront-net-target-name
    check_cloudfront__route53_alias_record_set_requires_a_cloudfront_net_target_name.py:60
    assert listed[0]["AliasTarget"]["DNSName"] == f"{dist_domain}."
    AssertionError: expected the stored alias target to echo the distribution's domain name with a trailing dot,
                    got '127.0.0.1:46343/_aws/cloudfront/e7iycgpktansf3.'

  Expected: AliasTarget.DNSName reads back as the distribution's CloudFront domain name with a trailing dot — a fully qualified DNS name (host labels only, no path), paired with HostedZoneId Z2FDTNDATAQYW2.
  Actual: an authority with '/_aws/cloudfront/<id>' embedded in it, lowercased, with a trailing dot. The host/port/id are per-run values; the defect is the presence of a path component in a DNS-name member.
  Corroborating: the same non-name value is returned directly by CreateDistribution/GetDistribution in the cloudfront service's failing checks (e.g. cloudfront.op-contract-create-distribution: 'expected a hostname DomainName, got 127.0.0.1:39755/_aws/cloudfront/E7IYCGPKTANSF3').

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout; replay the behavioral suite (simparity-behavioral-aws-v1).
2. CreateDistribution with the managed CachingOptimized cache policy (658327ea-f89d-4fab-a63d-7e88639e58f6) and note Distribution.DomainName.
3. Create a Route 53 public hosted zone and ChangeResourceRecordSets an A alias record whose AliasTarget is {HostedZoneId: Z2FDTNDATAQYW2, DNSName: <that DomainName>, EvaluateTargetHealth: false}.
4. ListResourceRecordSets on the zone and read the stored AliasTarget.DNSName: it contains an embedded '/_aws/cloudfront/<id>' path instead of being a DNS name with a trailing dot.
5. Re-run cloudfront__route53.alias-record-set-requires-a-cloudfront-net-target-name.
