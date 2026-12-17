Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.update-service-empty-gateway-connectors-drops-gateway-routes
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.update-service-empty-gateway-connectors-drops-gateway-routes|run#36|AssertionError|assert gone == ("ResourceNotFoundException", "Gateway route not found."), (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# Implement ecs DescribeGatewayRoute: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeGatewayRoute

## Description
`DescribeGatewayRoute` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/ops/describe_gateway_route.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DescribeGatewayRoute` call, so each one unblocks only when `DescribeGatewayRoute` works: `ecs.update-service-empty-gateway-connectors-drops-gateway-routes`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/ops/describe_gateway_route.rs`. Replaying the corpus, the emulator refused the `DescribeGatewayRoute` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_ecs_update_service_empty_gateway_connectors_drops_gateway_routes.py", line 413, in run
    assert gone == ("ResourceNotFoundException", "Gateway route not found."), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: describing the removed route answered ('NotImplemented', 'operation DescribeGatewayRoute is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the ecs emulator
Call DescribeGatewayRoute and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
