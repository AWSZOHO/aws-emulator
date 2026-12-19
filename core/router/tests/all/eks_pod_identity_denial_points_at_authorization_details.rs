// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — a refusal served to a POD IDENTITY credential closes
//! with the pointer at that decision's authorization details, and the id it names resolves —
//! is driven, over the same four decision causes, by
//! `crate::eks_pod_identity_denial_authorization_details_resolve`, which reaches the credential
//! down the path a refused pod really walks (the cluster's published Kubernetes endpoint, the
//! pod-bound token and the EKS Auth exchange) instead of the shorter road this suite took. The
//! clause's own text stays `crate::iam_authorization_details_pointer`'s, and what such a
//! credential MAY DO stays `crate::eks_pod_identity_credentials_are_scoped_to_the_role`'s.
//!
//! The two suites asserted one rule twice over three mounted services apiece, and this test
//! target links every service crate: keeping the copy that walks the real path keeps the
//! coverage and the binary within the size the release can link.
