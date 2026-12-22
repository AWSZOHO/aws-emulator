// SPDX-License-Identifier: CC0-1.0

//! How many file systems of each KIND a sandbox session may mount.
//!
//! `ToolsFileSystemConfigurations` — the `filesystemConfigurations` both sandbox
//! families take (`CreateBrowser`, `CreateCodeInterpreter`) — carries
//! `@length(0..10)`, and its own documentation states the limit the list length does
//! not: "You can specify up to 4 configurations. The maximum is 2 Amazon Simple
//! Storage Service (Amazon S3) Files access points and 2 Amazon Elastic File System
//! (Amazon EFS) access points"
//! (`smithy_query(query="doc",shape="ToolsFileSystemConfigurations")`).
//!
//! That is a bound on the entries OF ONE KIND rather than on the list, so the
//! framework's constraint walk cannot refuse it: a third S3 Files access point keeps
//! the list well inside its ten entries. The handler refuses it instead, through this
//! one reading, so the two operations that take the member cannot admit different
//! sandboxes.

use crate::ops::types::{
    ToolsFileSystemConfiguration, ValidationException, ValidationExceptionField,
};

use super::VALIDATION_REASON_FIELD_VALIDATION_FAILED;

/// The member a sandbox's file systems arrive under, as a refusal of them names it.
pub const FILESYSTEM_CONFIGURATIONS_MEMBER: &str = "filesystemConfigurations";

/// How many Amazon S3 Files access points one session mounts at most (see the module
/// docs).
pub const MAX_S3_FILES_CONFIGURATIONS: usize = 2;

/// How many Amazon EFS access points one session mounts at most (see the module docs).
pub const MAX_EFS_CONFIGURATIONS: usize = 2;

/// How the documentation names each kind, as a refusal of one names it.
const S3_FILES_ACCESS_POINTS: &str = "S3 Files access point";
const EFS_ACCESS_POINTS: &str = "EFS access point";

/// The modelled refusal a `filesystemConfigurations` list earns, or `None` when every
/// kind in it is inside its own maximum.
///
/// The sentence states the maximum the request broke and the kind it broke it for — the
/// bound is the whole statement, so nothing of the request is echoed back. The member
/// that failed is named in the `fieldList` the shape declares for exactly that.
pub fn refusal_for_filesystem_configurations(
    requested: Option<&[ToolsFileSystemConfiguration]>,
) -> Option<ValidationException> {
    let requested = requested?;
    let mut s3_files = 0usize;
    let mut efs = 0usize;
    for one in requested {
        match one {
            ToolsFileSystemConfiguration::s3FilesConfiguration(_) => s3_files += 1,
            ToolsFileSystemConfiguration::efsConfiguration(_) => efs += 1,
        }
    }
    for (named, kind, maximum) in [
        (s3_files, S3_FILES_ACCESS_POINTS, MAX_S3_FILES_CONFIGURATIONS),
        (efs, EFS_ACCESS_POINTS, MAX_EFS_CONFIGURATIONS),
    ] {
        if named > maximum {
            let message = format!("At most {maximum} {kind} configurations are allowed");
            return Some(ValidationException {
                reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
                field_list: Some(vec![ValidationExceptionField {
                    name: FILESYSTEM_CONFIGURATIONS_MEMBER.to_string(),
                    message: message.clone(),
                }]),
                message,
            });
        }
    }
    None
}
