Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-catalog-describe-standards
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-catalog-describe-standards
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|DescribeStandards|2xx->2xx|$.Standards[Name="CIS Google Cloud Platform Foundation Benchmark v4.0.0"]
Issue-Key: securityhub|DescribeStandards|2xx->2xx|$.Standards[Name="CRI Profile v2.2.0"]
Issue-Finder-Service: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Trace-Services: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# securityhub DescribeStandards serves an incomplete standards catalog: CIS GCP Foundation Benchmark v4.0.0 and CRI Profile v2.2.0 are missing

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStandards

## Description
Cause 1 of 1: DescribeStandards returns a standards catalog that is missing entries AWS serves, so a client enumerating the available security standards sees a short list.

AWS: Smithy: DescribeStandards -> GET /standards, 200, output DescribeStandardsResponse.Standards (list of Standard), paginated {inputToken NextToken, outputToken NextToken, items Standards, pageSize MaxResults}; Standard members StandardsArn, Name, Description, EnabledByDefault, Provider (enum StandardsProvider: 'The cloud provider whose resources the standard evaluates. For example, AWS, Azure, or GCP'), StandardsManagedBy. AWS returns the FULL managed-standards catalog for the region on an unfiltered call (optionally narrowed by the Providers query parameter), each entry carrying its region-qualified standards ARN, the standard's documented description, EnabledByDefault, the evaluating cloud provider, and StandardsManagedBy {Company, Product}. The recording shows, among others, a GCP-provider standard named 'CIS Google Cloud Platform Foundation Benchmark v4.0.0' with ARN of the form arn:aws:securityhub:<region>::standards/cis-gcp-foundation-benchmark/v/4.0.0, Provider 'GCP', EnabledByDefault false, StandardsManagedBy {Company: 'AWS', Product: 'Security Hub'}, and an AWS-provider standard named 'CRI Profile v2.2.0' with ARN of the form arn:aws:securityhub:<region>::standards/cri-profile/v/2.2.0, Provider 'AWS', EnabledByDefault false, same StandardsManagedBy. (Region in those ARNs is whatever region the request is served for; it is not a fixed value.)

Emulator: the emulator answers 200 with a Standards list that omits those catalog entries entirely: replay reports $.Standards[Name="CIS Google Cloud Platform Foundation Benchmark v4.0.0"]: missing (got None) and $.Standards[Name="CRI Profile v2.2.0"]: missing (got None). The status is right and the shape of the entries that ARE served is right; the catalog's membership is short. The seeded catalog appears to predate the GCP-provider standards and the CRI Profile v2.2 standard, i.e. it is a stale, hand-truncated list rather than the current managed-standards set.

Why: a client that enumerates standards to pick one to enable -- the normal first step before BatchEnableStandards / GetEnabledStandards -- never sees these standards and cannot subscribe to them, and any code that resolves a standard ARN by looking up its Name in DescribeStandards output fails with 'not found' against the emulator while succeeding against AWS. Multi-cloud (Azure/GCP provider) coverage is invisible, so Providers=GCP filtering also returns an empty or short page. Conformance tooling that asserts the catalog contains a given standard reports a false negative.

Fix: the DescribeStandards handler's seeded standards catalog (the static managed-standards table the operation serves from, in the securityhub service crate's standards catalog/state module) must be extended to the full managed set, including the GCP-provider CIS Google Cloud Platform Foundation Benchmark v4.0.0 and CRI Profile v2.2.0, each with its region-qualified StandardsArn built from the request's region, its documented Description, EnabledByDefault, Provider and StandardsManagedBy {Company: 'AWS', Product: 'Security Hub'}; the Providers query filter must then narrow over that full set.

Related but NOT covering this: open issue 20261119T005715Z-securityhub-listsecuritycontroldefinitions-serves-a-truncated-text-divergent-control.md reports the same class of staleness for ListSecurityControlDefinitions; it carries that operation's replay key, not this one's, so DescribeStandards is filed separately here.

Traces: securityhub-catalog-describe-standards#task#1.

## Evidence
Fixture securityhub-catalog-describe-standards, step task#1, operation DescribeStandards (GET /standards).
Expected status 200, actual status 200 -- divergence is in the response body.
Replay detail:
  $.Standards[Name="CIS Google Cloud Platform Foundation Benchmark v4.0.0"]: missing (expected {'Description': 'The Center for Internet Security (CIS) Google Cloud Platform Foundation Benchmark v4.0.0 is a set of security configuration best practices for Google Cloud Platform. This Security Hub standard automatically checks your compliance readiness against a subset of CIS requirements.', 'EnabledByDefault': False, 'Name': 'CIS Google Cloud Platform Foundation Benchmark v4.0.0', 'StandardsArn': 'arn:aws:securityhub:us-west-2::standards/cis-gcp-foundation-benchmark/v/4.0.0', 'StandardsManagedBy': {'Company': 'AWS', 'Product': 'Security Hub'}, 'Provider': 'GCP'}, got None)
  $.Standards[Name="CRI Profile v2.2.0"]: missing (expected {'Description': 'Cyber Risk Institute (CRI) Profile v2.2 compliance standard for financial services', 'EnabledByDefault': False, 'Name': 'CRI Profile v2.2.0', 'StandardsArn': 'arn:aws:securityhub:us-west-2::standards/cri-profile/v/2.2.0', 'StandardsManagedBy': {'Company': 'AWS', 'Product': 'Security Hub'}, 'Provider': 'AWS'}, got None)
The 'us-west-2' segment of each ARN is the recording's region, not a required literal; the required part is the standards/<slug>/v/<version> path and the AWS-managed StandardsManagedBy pair.
Model reference: Smithy DescribeStandards (GET /standards, 200, paginated on Standards) and shape Standard {StandardsArn, Name, Description, EnabledByDefault, Provider: StandardsProvider enum, StandardsManagedBy}.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture securityhub-catalog-describe-standards, step task#1 -- or equivalently call securityhub DescribeStandards with no filters: GET /standards (sigv4, service securityhub).
3. Inspect the Standards array in the 200 response and look up entries by Name.
4. Observe no entry with Name 'CIS Google Cloud Platform Foundation Benchmark v4.0.0' (Provider GCP) and no entry with Name 'CRI Profile v2.2.0'; AWS returns both as part of the managed-standards catalog.
5. Also call DescribeStandards with Providers=GCP and observe the GCP-provider standard is absent there too.
