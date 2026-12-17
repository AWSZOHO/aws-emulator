Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb.backend-server-policy-naming-an-absent-policy-rejected elb.listener-stickiness-policy-on-a-backend-port-rejected
Issue-Shape-Id: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Key: elb.backend-server-policy-naming-an-absent-policy-rejected|run#12|AssertionError|assert got == expected, f"naming an absent policy gave {got!r}, expected {expected!r}"
Issue-Key: elastic-load-balancing|SetLoadBalancerPoliciesForBackendServer|NotImplemented
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# Implement elastic-load-balancing SetLoadBalancerPoliciesForBackendServer: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetLoadBalancerPoliciesForBackendServer

## Description
`SetLoadBalancerPoliciesForBackendServer` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/src/ops/set_load_balancer_policies_for_backend_server.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `SetLoadBalancerPoliciesForBackendServer` call, so each one unblocks only when `SetLoadBalancerPoliciesForBackendServer` works: `elb.backend-server-policy-naming-an-absent-policy-rejected`, `elb.listener-stickiness-policy-on-a-backend-port-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/src/ops/set_load_balancer_policies_for_backend_server.rs`. Replaying the corpus, the emulator refused the `SetLoadBalancerPoliciesForBackendServer` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_elb_backend_server_policy_naming_an_absent_policy_rejected.py", line 134, in run
    assert got == expected, f"naming an absent policy gave {got!r}, expected {expected!r}"
           ^^^^^^^^^^^^^^^
AssertionError: naming an absent policy gave ('NotImplemented', 'operation SetLoadBalancerPoliciesForBackendServer is scaffolded but not implemented in this emulator'), expected ('PolicyNotFound', 'There is no policy with name sim2real-nobsp-948ee9180d45 for load balancer sim2real-pol-cba450396ef1')

## Steps to Reproduce
Boot the elastic-load-balancing emulator
Call SetLoadBalancerPoliciesForBackendServer and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
