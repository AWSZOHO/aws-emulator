// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of ONE rule, whose rows its sibling carries.
//!
//! What it held: tags written by Amazon EC2's own `CreateTags` read back as rows of the Resource
//! Groups Tagging index, over the resource kinds and tag-set shapes.
//!
//! That rule — a resource has ONE tag set, held by the service that owns it, and the tagging
//! index reports that set under the ARN its owner mints, selected by `TagFilters` and narrowed by
//! `ResourceTypeFilters` — is pinned by the sibling it named itself,
//! `ec2_launch_tags_reach_the_tagging_index`, for the tags a create and a launch write through
//! `TagSpecifications`: the projection the two services have to agree on is the same one, and
//! that `CreateTags` stores what it was given is the EC2 crate's own suites'.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a second driving
//! of a rule a sibling pins is the first thing to go.
