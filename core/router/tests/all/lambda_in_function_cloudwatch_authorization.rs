// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the in-function CloudWatch authorization
//! rule, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! nothing in this checkout can remove a file.
//!
//! It deployed probe functions and their execution roles as one stack and drove each row's
//! metric call from inside a running handler, asserting the rule that a CloudWatch operation
//! whose IAM action supports no resource types is decided against the identity-based policies
//! in force on the function's execution role — an explicit `Deny` winning over every `Allow`, a
//! grant scoped to one alarm's ARN covering no action judged over every resource, the refusal
//! worded as the principal, the action and the rule that withheld the grant, and the refused
//! call persisting nothing.
//!
//! Every part of that is driven by the crates that OWN the two sides, each over a table rather
//! than over the one estate this file deployed, and each with Lambda, Amazon CloudWatch,
//! CloudWatch Logs, IAM and the token service mounted on ONE engine — so the in-function seam is
//! read there too, which is what this file was once kept here for. In the Lambda crate,
//! `handler_observability_sdk` drives a
//! running handler's own SDK calls to CloudWatch and CloudWatch Logs, served and refused, and
//! pins the refusal's sentence spelled out; its `handler_stamped_metric_authorization` drives
//! the publish under a role granted nothing and then under one that is, asserting both halves —
//! what the SDK handed the guest, and what CloudWatch itself holds for that series afterwards;
//! and its `handler_published_metric_drives_its_alarm_action` drives the published datapoint on
//! into the alarm it moves. On the deciding side, the CloudWatch crate's own
//! `metric_identity_authorization` and `metric_identity_authorization_callers` span the
//! documents a principal may hold — including the grant scoped to one alarm's ARN — and
//! `metric_session_scope_authorization` spans the session policies a vended credential is capped
//! by.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! the owning crates already span, over a stack-deployed estate and an interpreted handler, is
//! where that reach is bought most cheaply. It asserts nothing, on purpose.
