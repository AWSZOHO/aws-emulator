// SPDX-License-Identifier: CC0-1.0

//! The rule this suite was opened for — that a failed
//! `AWS::KinesisFirehose::DeliveryStream`'s `ResourceStatusReason` quotes the exception the
//! provider's SDK raised, diagnostic and all — is pinned in the CloudFormation crate's own
//! target instead, by
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/firehose_refused_resource_sdk_diagnostic.rs`.
//!
//! It mounts Amazon Data Firehose beside CloudFormation on a router of its own there rather
//! than here, because this crate's `tests/all` binary links every service crate and every
//! router suite and is at the limit the x86-64 release can link: a suite the CloudFormation
//! crate's own target can carry adds nothing to it. This file is kept as the pointer to that
//! home, so the next reader looking for the suite under this name finds it.
