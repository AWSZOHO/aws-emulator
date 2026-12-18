Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.egress-authorize-with-source-group-owner-id-rejected ec2.egress-authorize-with-top-level-cidr-ip-rejected ec2.egress-top-level-rule-members-rejected ec2.authorize-egress-top-level-to-port-rejected ec2.security-group-default-egress-revoke-by-top-level-cidr-rejected ec2.egress-tcp-rule-without-a-port-range-rejected ec2.egress-udp-rule-with-only-a-from-port-rejected ec2.security-group-icmp-all-types-with-one-code-rejected ec2.security-group-ingress-permission-without-a-protocol-rejected ec2.authorize-ingress-icmpv6-without-ports-stored-as-all-types-and-codes
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.egress-authorize-with-source-group-owner-id-rejected|run#9|AssertionError|assert got == expected, f"egress with SourceSecurityGroupOwnerId answered {got!r}, expected {expected!r}"
Issue-Key: ec2.egress-authorize-with-top-level-cidr-ip-rejected|run#12|AssertionError|assert got == want, f"top-level CidrIp answered {got!r}, expected {want!r}"
Issue-Key: ec2.egress-top-level-rule-members-rejected|run#11|AssertionError|assert got == ("UnknownParameter", "The parameter FromPort is not recognized"), (
Issue-Key: ec2.authorize-egress-top-level-to-port-rejected|run#10|AssertionError|assert alone == unknown, f"top-level ToPort alone: expected {unknown!r}, got {alone!r}"
Issue-Key: ec2.security-group-default-egress-revoke-by-top-level-cidr-rejected|run#14|AssertionError|assert got == ("UnknownParameter", "The parameter CidrIp is not recognized"), (
Issue-Key: ec2.egress-tcp-rule-without-a-port-range-rejected|run#15|AssertionError|assert got == expected, f"a TCP egress rule with no port range answered {got!r}, expected {expected!r}"
Issue-Key: ec2.egress-udp-rule-with-only-a-from-port-rejected|run#15|AssertionError|assert got == expected, f"a UDP rule with only FromPort answered {got!r}, expected {expected!r}"
Issue-Key: ec2.security-group-icmp-all-types-with-one-code-rejected|run#13|AssertionError|assert (code, message) == ("InvalidParameterValue", "Wildcard ICMP type MUST have wildcard ICMP code"), (
Issue-Key: ec2.security-group-ingress-permission-without-a-protocol-rejected|run#17|AssertionError|assert (code, message) == _NO_PROTOCOL, (
Issue-Key: ec2.authorize-ingress-icmpv6-without-ports-stored-as-all-types-and-codes|run#11|KeyError|open_shape = (open_rule[0]["IpProtocol"], open_rule[0]["FromPort"], open_rule[0]["ToPort"])
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 5eb4691145a5b5c1041683c37df2dbe1c09d0fb6

# EC2 security-group rule refusals use the emulator's own codes and wording, and an ICMPv6 all-types rule reads back without FromPort/ToPort (5 causes)

> _Note: this issue was identified against the code base at commit `5eb4691145a5b5c1041683c37df2dbe1c09d0fb6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AuthorizeSecurityGroupEgress

## Description
Five net-new root causes in one service, all in the security-group rule path. None is carried by an open issue (the nearest, 20261217T212524Z-ec2-refusals-answer-the-wrong-error-code-or.md, lists other operations' replay keys).

Cause 1 of 5: the Classic top-level rule parameters are refused as InvalidParameterValue instead of UnknownParameter.
AWS: on AuthorizeSecurityGroupEgress / RevokeSecurityGroupEgress the EC2-Classic top-level members (CidrIp, FromPort, ToPort, SourceSecurityGroupOwnerId — all still present in the Smithy input shape AuthorizeSecurityGroupEgressRequest) are not recognized; the refusal is code `UnknownParameter` with message 'The parameter <MemberName> is not recognized', the fixed text being 'The parameter ' / ' is not recognized' and the variable part the request's member name in its API spelling.
Emulator: code `InvalidParameterValue`, message 'The parameter <lowerCamelMember> is not supported for this operation. Use ipPermissions instead' — e.g. 'The parameter cidrIp is not supported for this operation. Use ipPermissions instead', 'The parameter sourceSecurityGroupOwnerId is not supported for this operation. Use ipPermissions instead', 'The parameter toPort is not supported ...', 'The parameter fromPort is not supported ...'.
Why: a client that branches on UnknownParameter (every SDK retry/compat shim does) treats the call as a parameter-value problem and retries with a different value.
Fix: the refusal in the AuthorizeSecurityGroupEgress/RevokeSecurityGroupEgress (and Ingress) validation.
Traces: ec2.egress-authorize-with-source-group-owner-id-rejected, ec2.egress-authorize-with-top-level-cidr-ip-rejected, ec2.egress-top-level-rule-members-rejected, ec2.authorize-egress-top-level-to-port-rejected, ec2.security-group-default-egress-revoke-by-top-level-cidr-rejected.

Cause 2 of 5: a TCP/UDP permission without a port range is refused with the emulator's own message.
AWS: code `InvalidParameterValue`, message 'Invalid value for portRange. Must specify both from and to ports with TCP/UDP.' (fixed text, no variable part).
Emulator: `InvalidParameterValue` with "ipPermissions.1 must specify both fromPort and toPort for protocol 'tcp'" (and 'udp').
Why: the message is the only machine-readable detail AWS gives for this class; clients that match it (and users reading it) see a different contract.
Fix: that message in the ipPermissions validation.
Traces: ec2.egress-tcp-rule-without-a-port-range-rejected, ec2.egress-udp-rule-with-only-a-from-port-rejected.

Cause 3 of 5: an ICMP permission with FromPort -1 (all types) and a concrete code is refused as InvalidPermission.Malformed.
AWS: recorded behavior only — the refusal AWS returns for this class is neither `InvalidPermission.Malformed` nor the emulator's text.
Emulator: ('InvalidPermission.Malformed', 'ipPermissions.1 starts at -1 (all types), so toPort must be -1 too').
Why: a client keying on the error code mis-classifies a malformed-permission refusal.
Fix: the ICMP branch of the ipPermissions validation.
Traces: ec2.security-group-icmp-all-types-with-one-code-rejected.

Cause 4 of 5: a permission with no IpProtocol is refused as MissingParameter naming an indexed wire path.
AWS: recorded behavior only — AWS does not word this refusal as the emulator does.
Emulator: ('MissingParameter', 'The request must contain the parameter ipPermissions.1.ipProtocol').
Why: same mis-classification; the indexed wire path is not AWS's phrasing for the member.
Fix: the ipPermissions validation.
Traces: ec2.security-group-ingress-permission-without-a-protocol-rejected.

Cause 5 of 5: an ICMPv6 rule authorized without ports reads back without FromPort/ToPort.
AWS: an icmpv6 permission authorized with no port range is stored as all types and all codes, i.e. DescribeSecurityGroups / DescribeSecurityGroupRules report FromPort -1 and ToPort -1 for that rule.
Emulator: the rule comes back with neither member — the check fails with `KeyError: 'FromPort'`.
Why: a client reading its own rules back cannot tell the rule's scope, and a round-trip (read then re-authorize) loses it.
Fix: the security-group rule state/serializer for icmpv6.
Traces: ec2.authorize-ingress-icmpv6-without-ports-stored-as-all-types-and-codes.

## Evidence
Expected (AWS) vs Actual (emulator):
1) UnknownParameter 'The parameter CidrIp is not recognized' vs InvalidParameterValue 'The parameter cidrIp is not supported for this operation. Use ipPermissions instead' (same for FromPort/ToPort/SourceSecurityGroupOwnerId).
2) InvalidParameterValue 'Invalid value for portRange. Must specify both from and to ports with TCP/UDP.' vs InvalidParameterValue "ipPermissions.1 must specify both fromPort and toPort for protocol 'tcp'".
3) emulator: ('InvalidPermission.Malformed', 'ipPermissions.1 starts at -1 (all types), so toPort must be -1 too').
4) emulator: ('MissingParameter', 'The request must contain the parameter ipPermissions.1.ipProtocol').
5) icmpv6 rule read back with no FromPort/ToPort — KeyError: 'FromPort'; AWS reports -1/-1.

## Steps to Reproduce
1) AuthorizeSecurityGroupEgress(GroupId=sg, CidrIp='10.0.0.0/8', IpProtocol='tcp', FromPort=80, ToPort=80) — compare code/message; repeat with SourceSecurityGroupOwnerId and with ToPort beside IpPermissions, and RevokeSecurityGroupEgress with top-level CidrIp.
2) AuthorizeSecurityGroupEgress with IpPermissions=[{'IpProtocol':'tcp','IpRanges':[{'CidrIp':'10.0.0.0/8'}]}] (no ports) and the udp variant with only FromPort.
3) AuthorizeSecurityGroupIngress with IpPermissions=[{'IpProtocol':'icmp','FromPort':-1,'ToPort':0,...}].
4) AuthorizeSecurityGroupIngress with a permission omitting IpProtocol.
5) AuthorizeSecurityGroupIngress with IpProtocol='icmpv6' and no ports, then DescribeSecurityGroups and read the rule's FromPort/ToPort.
