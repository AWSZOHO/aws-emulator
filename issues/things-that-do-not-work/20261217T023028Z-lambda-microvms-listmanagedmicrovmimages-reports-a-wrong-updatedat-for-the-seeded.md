Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-catalog-list-managed-microvm-images
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-catalog-list-managed-microvm-images
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|ListManagedMicrovmImages|2xx->2xx|$.items[*]
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0

# ListManagedMicrovmImages reports a wrong updatedAt for the seeded managed image catalog

> _Note: this issue was identified against the code base at commit `4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListManagedMicrovmImages

## Description
Cause 1 of 1: the AWS-owned managed microVM image catalog is a FIXED catalog, not per-account state: every caller sees the same managed image entries with the same timestamps. The emulator seeds that catalog with a `createdAt` that matches AWS exactly but an `updatedAt` that does not, so the catalog row it serves is not the catalog row AWS serves.

  AWS: recorded behavior only (the Smithy model defines the managed-image projection — `imageArn`, `createdAt` and `updatedAt` — but states no values). The recording shows ListManagedMicrovmImages returning 200 with the `al2023-1` managed-image row carrying a specific, constant `createdAt` and a specific, constant `updatedAt`; both are catalog constants, which is exactly why the replay asserts on them rather than shaping them out the way it shapes out genuinely per-run timestamps elsewhere in this corpus.
  Emulator: 200 (status correct) and the same `imageArn`, and `createdAt` matches to the millisecond — but `updatedAt` is a different constant (it serves 1790702978.629 where AWS's catalog row carries 1796863295.588). Because `createdAt` is reproduced exactly, this is not clock skew or a per-run value: it is a wrong constant in the seeded catalog.
  Why: a client that keys a cache, a staleness check or an "is there a newer managed base image?" comparison off the managed catalog's `updatedAt` computes the wrong answer, and does so consistently rather than intermittently.
  Fix: the seeded managed-microvm-image catalog data (the state fixture/table the managed-image listing projects from) — the `updatedAt` constant for the managed base images must match AWS's catalog, the same way `createdAt` already does.
  Traces: lambda-microvms-catalog-list-managed-microvm-images#task#1.

## Evidence
Fixture lambda-microvms-catalog-list-managed-microvm-images, step task#1 (ListManagedMicrovmImages):
  status: 200 expected AND returned
  $.items[0]: reported as missing+extra, i.e. the expected object and the served object differ on one member.

  Expected: {'imageArn': 'arn:aws:lambda:us-west-2:aws:microvm-image:al2023-1', 'createdAt': 1781715610.862, 'updatedAt': 1796863295.588}
  Actual:   {'imageArn': 'arn:aws:lambda:us-west-2:aws:microvm-image:al2023-1', 'createdAt': 1781715610.862, 'updatedAt': 1790702978.629}

`imageArn` and `createdAt` agree exactly; only `updatedAt` diverges. The matching `createdAt` is the evidence that these are seeded catalog constants and not clock-derived per-run values, so the divergence is a wrong seed rather than an environment difference.

Smithy grounding: ListManagedMicrovmImages projects managed images with `imageArn`, `createdAt` (Timestamp) and `updatedAt` (Timestamp); the model states no values for the AWS-owned catalog, so the values are recorded behavior only. The specific epoch numbers above are the recording's values quoted as evidence of the mismatch — the requirement is that the managed catalog's `updatedAt` be the same constant AWS serves, not that any one number be hard-coded.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Call ListManagedMicrovmImages — fixture lambda-microvms-catalog-list-managed-microvm-images, step task#1.
3. Compare `$.items[0]` for the `arn:aws:lambda:us-west-2:aws:microvm-image:al2023-1` managed image against the recorded response: `imageArn` and `createdAt` match, `updatedAt` does not.
4. The managed catalog's `updatedAt` must agree with the recording for the same reason `createdAt` already does before this is closed.
