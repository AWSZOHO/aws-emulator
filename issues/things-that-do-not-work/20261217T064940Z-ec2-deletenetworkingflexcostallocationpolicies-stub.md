Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-flex-cost-allocation-policy-delete-id-count-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-flex-cost-allocation-policy-delete-id-count-bounds ec2-flex-cost-allocation-policy-id-pattern-on-delete ec2-networking-flex-cost-allocation-policy-id-length-bounds
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|stub:DeleteNetworkingFlexCostAllocationPolicies
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# Implement ec2 DeleteNetworkingFlexCostAllocationPolicies: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteNetworkingFlexCostAllocationPolicies

## Description
`DeleteNetworkingFlexCostAllocationPolicies` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ec2-amazonec2/src/ops/delete_networking_flex_cost_allocation_policies.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `DeleteNetworkingFlexCostAllocationPolicies` call, so each one unblocks only when `DeleteNetworkingFlexCostAllocationPolicies` works: `ec2-flex-cost-allocation-policy-delete-id-count-bounds#task#1`, `ec2-flex-cost-allocation-policy-delete-id-count-bounds#task#2`, `ec2-flex-cost-allocation-policy-id-pattern-on-delete#task#2`, `ec2-networking-flex-cost-allocation-policy-id-length-bounds#task#3`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ec2-amazonec2/src/ops/delete_networking_flex_cost_allocation_policies.rs`. Replaying the corpus, the emulator refused the `DeleteNetworkingFlexCostAllocationPolicies` call: status: expected 200, got 501
$.DeleteNetworkingFlexCostAllocationPoliciesResponse: missing (expected {'requestId': '<shaped-not-asserted>', 'failed': {'item': {'failureCode': 'ResourceNotFound', 'failureReason': "The flex-cost-allocation-policy ID 'fcap-a0000000000000000' does not exist", 'resourceId': 'fcap-a0000000000000000'}}, 'successful': ''}, got None)

## Steps to Reproduce
Boot the ec2 emulator
Call DeleteNetworkingFlexCostAllocationPolicies and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
