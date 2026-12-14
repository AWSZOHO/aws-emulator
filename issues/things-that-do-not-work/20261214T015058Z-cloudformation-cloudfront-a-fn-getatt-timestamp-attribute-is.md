Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete
Issue-Key: cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete|run#29|AssertionError|assert _iso_ms(kg["LastModifiedTime"]) == out["KeyGroupLastModifiedTime"], (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e4f5508bde4cfa5f84dad4930913c99ac505403c

# cloudformation__cloudfront: a Fn::GetAtt timestamp attribute is rendered into stack Outputs with trailing fractional zeros stripped ('.28Z'), not AWS's fixed three-digit millisecond ISO-8601

> _Note: this issue was identified against the code base at commit `e4f5508bde4cfa5f84dad4930913c99ac505403c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
ONE net-new cause.

Cause 1 of 1: the value CloudFormation publishes for a stack Output whose Value is `{"Fn::GetAtt": ["<KeyGroup>", "LastModifiedTime"]}` over an AWS::CloudFront::KeyGroup is rendered with a variable-length fractional-second field: trailing zeros are stripped, so a millisecond value ending in 0 is emitted with two fractional digits ('....28Z') instead of three ('....280Z'). Failing check: cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete.

AWS: Smithy — com.amazonaws.cloudfront#KeyGroup.LastModifiedTime is a required member targeting `timestamp` (likewise PublicKey.CreatedTime); CloudFront serves it over its REST-XML wire as UTC ISO-8601. CloudFormation resolves Fn::GetAtt on that attribute into DescribeStacks' Outputs[].OutputValue as a STRING, and that string is the same UTC ISO-8601 form AWS uses for CloudFront timestamps: `<yyyy>-<MM>-<dd>T<HH>:<mm>:<ss>.<SSS>Z` — exactly three fractional digits, zero-padded, with a literal 'Z'. The three-digit millisecond form is the form this project's own recorded corpus shows for CloudFormation timestamps (see the related open issue 20261209T114523Z-cloudformation-timestamps-are-serialized-with-microsecond-precision-instead-of.md, which records '2026-12-01T16:15:28.165Z' as the reference shape). The instant itself is a per-run value; the FORM — UTC, 'Z', exactly three zero-padded fractional digits — is the requirement. Beyond the padding, AWS also keeps the GetAtt string and the CloudFront API read of the same attribute byte-identical: GetKeyGroup's KeyGroup.LastModifiedTime rendered in that form equals the stack's OutputValue.

Emulator: the fractional field is emitted without zero padding / with trailing zeros stripped. In the replay the CloudFront control plane read GetKeyGroup returned LastModifiedTime whose millisecond-precision rendering is '2026-12-14T01:44:29.280Z', while the stack Output KeyGroupLastModifiedTime for Fn::GetAtt [KeyGroup, LastModifiedTime] over the same resource was '2026-12-14T01:44:29.28Z' — the same instant, one digit short. The check asserts the two are equal and fails with `GetKeyGroup LastModifiedTime '2026-12-14T01:44:29.280Z' != GetAtt '2026-12-14T01:44:29.28Z'`. The defect is latent for ~90% of instants and surfaces only when the millisecond value is a multiple of 10, which is why the sibling assertion on PublicKey CreatedTime passed in the same run: it is a formatting rule, not a one-off value.

Why: a client that reads a timestamp Output and parses it with an AWS-shaped millisecond ISO-8601 parser (strict `%Y-%m-%dT%H:%M:%S.%fZ` with three digits, or any fixed-width fractional parser) rejects or mis-parses the short form; a client that compares or hashes the Output string against the same attribute read back from CloudFront (exactly what this check does, and what any drift/consistency checker does) sees two different strings for one instant. Because the short form only appears for instants whose milliseconds end in zero, the breakage is intermittent and looks like a flake rather than a formatting bug.

Fix: the CloudFormation GetAtt attribute-to-string rendering for timestamp-typed resource attributes — the component that resolves Fn::GetAtt into Outputs[].OutputValue — must format with a fixed three-digit, zero-padded millisecond fraction rather than a trailing-zero-trimming float/decimal rendering. This is a different code path from the awsQuery XML timestamp member serializer named in open issue 20261209T114523Z-cloudformation-timestamps-are-serialized-with-microsecond-precision-instead-of.md (that one emits SIX fractional digits on XML timestamp members; this one emits FEWER than three on a GetAtt-resolved Output string), so that issue does not cover this cause; fixing the shared formatter used by both would close both. Use the same formatter for the CloudFront resource attributes exposed via GetAtt (KeyGroup.LastModifiedTime, PublicKey.CreatedTime) so the Output and the CloudFront read agree.

Traces: cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete.

## Evidence
Failing check cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete [mismatch], assertion at check line 250:

    assert _iso_ms(kg["LastModifiedTime"]) == out["KeyGroupLastModifiedTime"]
    AssertionError: GetKeyGroup LastModifiedTime '2026-12-14T01:44:29.280Z' != GetAtt '2026-12-14T01:44:29.28Z'

where the check's `_iso_ms` is documented as "CloudFront's millisecond-precision ISO8601 Z format, matching a GetAtt string output" and renders `dt.strftime("%Y-%m-%dT%H:%M:%S.") + f"{dt.microsecond // 1000:03d}Z"` — i.e. three zero-padded fractional digits.

Expected (AWS): the stack Output `KeyGroupLastModifiedTime`, declared as {"Value": {"Fn::GetAtt": ["KeyGroup", "LastModifiedTime"]}}, carries the KeyGroup's last-modified instant as UTC ISO-8601 with exactly three zero-padded fractional digits and a 'Z' suffix, byte-identical to the same instant from cloudfront GetKeyGroup. Fixed text: the '-' / 'T' / ':' / '.' separators and the trailing 'Z'; variable parts: the date, time and millisecond fields, which come from the emulator's own state for that key group (the instant '2026-12-14T01:44:29.280' here is one run's value, not part of the requirement).

Actual (emulator): DescribeStacks returned OutputValue '2026-12-14T01:44:29.28Z' for that Output — two fractional digits, the trailing zero of the 280 ms field dropped — while cloudfront GetKeyGroup returned the same instant, which renders as '2026-12-14T01:44:29.280Z'. Both calls are 200; no error code or status diverges, only the serialized representation.

The sibling assertion in the same check on {"Fn::GetAtt": ["PublicKey", "CreatedTime"]} vs cloudfront GetPublicKey CreatedTime passed in this run, consistent with a trailing-zero-stripping formatter that only diverges when the millisecond field is a multiple of 10.

Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31): com.amazonaws.cloudfront#KeyGroup.LastModifiedTime — required, target `timestamp`, "The date and time when the key group was last modified."; com.amazonaws.cloudfront#PublicKey.CreatedTime — required, target `timestamp`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Replay check cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete. It creates a stack containing an AWS::CloudFront::PublicKey and an AWS::CloudFront::KeyGroup holding it, with Outputs PublicKeyCreatedTime = {"Fn::GetAtt": ["PublicKey", "CreatedTime"]} and KeyGroupLastModifiedTime = {"Fn::GetAtt": ["KeyGroup", "LastModifiedTime"]}, and waits for CREATE_COMPLETE.
3. Read the stack Outputs with cloudformation DescribeStacks and read the key group with cloudfront GetKeyGroup(Id=<KeyGroupRef>).
4. Render the GetKeyGroup KeyGroup.LastModifiedTime as UTC ISO-8601 with exactly three zero-padded fractional digits and a 'Z' and compare it to the KeyGroupLastModifiedTime OutputValue: whenever the key group's last-modified instant has a millisecond field that is a multiple of 10, the OutputValue is one (or more) digits short — e.g. '...T01:44:29.28Z' against '...T01:44:29.280Z' — and the equality fails.
5. To see it deterministically, inspect any GetAtt-resolved timestamp Output whose source instant ends in a zero millisecond; retry the check until the generated instant has a trailing-zero millisecond field if needed.
