Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__logs__wafv2.sqli-query-string-request-blocked-and-logged-with-match-details-and-trace-id elbv2__logs__wafv2.waf-log-headers-hold-the-host-as-sent-with-no-forwarding-headers
Issue-Key: elbv2__logs__wafv2.sqli-query-string-request-blocked-and-logged-with-match-details-and-trace-id|run#57|AssertionError|assert isinstance(details, list) and len(details) == 1, (
Issue-Key: elbv2__logs__wafv2.waf-log-headers-hold-the-host-as-sent-with-no-forwarding-headers|run#48|AssertionError|assert hosts == [host], f"{path!r} record host headers are {hosts!r}, expected [{host!r}]"
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# elbv2__logs__wafv2: 2 net-new causes — WAF logs omit terminatingRuleMatchDetails and record the service endpoint instead of the client's Host header

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLoggingConfiguration

## Description
Two independent root causes in WAF logging for an ALB-associated web ACL.

Cause 1 of 2: a blocked SQLi request's log record has no terminatingRuleMatchDetails.
  AWS:      recorded behavior only. When a managed/SQLi match statement terminates a request with BLOCK, the WAF log record carries 'terminatingRuleMatchDetails' with at least one entry describing the match (condition type, location and matched data), alongside the terminating rule id and the x-amzn-trace-id of the request.
  Emulator: the blocked record's terminatingRuleMatchDetails is None — the member is absent entirely.
  Why:      the match details are the only machine-readable explanation of WHY a request was blocked; a security pipeline that triages blocks by condition type and matched data has nothing to read.
  Fix:      the WAFv2 logging record serializer / the SQLi match evaluation that must populate terminatingRuleMatchDetails.
  Traces:   elbv2__logs__wafv2.sqli-query-string-request-blocked-and-logged-with-match-details-and-trace-id

Cause 2 of 2: the logged Host header is the emulator's service endpoint, not the host the client sent.
  AWS:      recorded behavior only. A WAF log record's httpRequest.headers reproduce the headers as the client sent them: the 'host' header holds the host the request was addressed to, and no forwarding headers the client did not send are added.
  Emulator: the record's host header reads 'elasticloadbalancingv2.amazonaws.com:80' — the control-plane service endpoint — instead of the host the data-plane request carried.
  Why:      host-based triage, per-site filtering and any rule that correlates a block to a virtual host read a constant that has nothing to do with the request; the header is request-derived and must be echoed as sent.
  Fix:      the WAF log record's httpRequest.headers capture in the ALB data-plane path — copy the inbound request headers rather than synthesising a service host.
  Traces:   elbv2__logs__wafv2.waf-log-headers-hold-the-host-as-sent-with-no-forwarding-headers

## Evidence
Cause 1: 'AssertionError: blocked record terminatingRuleMatchDetails is None, expected one entry'.
Cause 2: "AssertionError: '/h33196480e051/own-name' record host headers are ['elasticloadbalancingv2.amazonaws.com:80'], expected ['127.0.0.1:43097']" — i.e. the host the data-plane request was sent to, whatever that is in the environment, not the control-plane endpoint.

## Steps to Reproduce
Associate a WAFv2 web ACL with an SQLi match rule (action BLOCK) to an ALB, enable logging to a CloudWatch Logs destination with PutLoggingConfiguration, then (1) send a request whose query string trips the SQLi statement and read the resulting log record's terminatingRuleMatchDetails, and (2) send a request through the ALB and read httpRequest.headers['host'] from its record.
