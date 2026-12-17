// SPDX-License-Identifier: CC0-1.0

//! The TOOLCHAIN a managed build image carries: the programs a build's commands find on
//! their `PATH` because the image provides them.
//!
//! # The rule this module implements
//!
//! A CodeBuild managed image is not a bare kernel: each one ships a documented set of
//! runtimes, package managers and command-line tools ("Docker images provided by CodeBuild"
//! and the build-environment reference list them per image), so a command of a buildspec
//! RESOLVES those names — `command -v git` answers, and a program written against the image
//! finds the tool it names. That is a fact about the IMAGE the build runs in, so it is read
//! off the image the build's effective environment names ([`super::build_image`]) and an
//! image this environment knows no filesystem of carries no toolchain either.
//!
//! What this environment PERFORMS with those tools is another question, and a narrower one:
//! the AWS CLI and the Docker CLI make the calls their commands really make
//! ([`super::build_tools`]), the runtimes a buildspec installed answer their version query
//! ([`super::runtime_versions`]), and `uname` answers what the image itself is
//! ([`uname_output`]). Every other invocation of a tool the image carries is one this
//! environment does not perform: the command does not run and says so, which a caller can
//! tell apart from a name the image has no program for at all (the shared session states
//! that distinction, `::service_common::posix_shell_session::EnvironmentPrograms::provides`).
//! Nothing here reports output, a status or a duration for work nothing performed.
//!
//! # Where the catalog comes from
//!
//! [`IMAGE_TOOLS`] is the tools AWS's own image documentation lists for the standard
//! images: the shell utilities beside the ones the session performs itself, the version
//! control client, the two CLIs, and the interpreter and package manager of each runtime the
//! image ships. They are the names a command line invokes them by.

use ::service_common::posix_shell_session::ProgramOutcome;

/// The programs a managed build image carries, as the names a command line invokes them by.
///
/// One list for every managed image: the standard images differ in the VERSIONS they ship,
/// which is what `runtime-versions` selects ([`super::runtime_versions`]), rather than in
/// which tools they carry. See this module's header for the source.
const IMAGE_TOOLS: &[&str] = &[
    // The version control client every image carries, which is how a build obtains a
    // repository its source does not name.
    "git",
    // The two CLIs the managed images carry, whose calls [`super::build_tools`] performs.
    "aws",
    "docker",
    // The kernel the image is built on, answered by [`uname_output`].
    UNAME_PROGRAM,
    // The interpreter and the package manager of each runtime the standard images ship.
    "python3",
    "pip3",
    "node",
    "npm",
    "yarn",
    "java",
    "javac",
    "mvn",
    "gradle",
    "go",
    "ruby",
    "gem",
    "bundle",
    "php",
    "composer",
    "dotnet",
    // The utilities the image provides beside the shell's own.
    "curl",
    "wget",
    "jq",
    "tar",
    "zip",
    "unzip",
    "make",
    "cmake",
    "openssl",
];

/// The program that writes what the SYSTEM the build runs on is.
const UNAME_PROGRAM: &str = "uname";

/// The kernel `uname` names, which is the one every managed build image is built on: the
/// Linux images are the whole of the catalog this environment knows a filesystem of
/// ([`super::build_image`]).
const KERNEL_NAME: &str = "Linux";

/// The `uname` options that ask for the kernel's NAME, and the one that asks for the
/// MACHINE the image runs on (`uname -s`, `uname -m`; an invocation with no option at all
/// writes the kernel name, which is `uname`'s documented default).
const KERNEL_NAME_OPTIONS: [&str; 2] = ["-s", "--kernel-name"];
/// See [`KERNEL_NAME_OPTIONS`].
const MACHINE_OPTIONS: [&str; 2] = ["-m", "--machine"];

/// The machine the managed images are built for, as the image's own name states it: the
/// repositories CodeBuild publishes name the architecture in the image id itself
/// (`amazonlinux-aarch64-standard`), and the images that name none are the x86-64 ones.
const AARCH64_MACHINE: &str = "aarch64";
/// See [`AARCH64_MACHINE`].
const X86_64_MACHINE: &str = "x86_64";

/// Whether the image `image` carries a program called `name`.
///
/// An image this environment knows no filesystem of carries no toolchain: nothing is claimed
/// about a custom image's contents, exactly as nothing is presented for its filesystem.
#[must_use]
pub fn carries(image: &str, name: &str) -> bool {
    super::build_image::distribution_of(image).is_some() && IMAGE_TOOLS.contains(&name)
}

/// What the program `name` of the image `image` answers for `arguments`, or `None` when the
/// image carries no program of that name or this environment performs nothing of that
/// invocation.
///
/// The one program answered here is `uname`: what it writes is a fact about the image the
/// build runs IN — the kernel it is built on and the machine its repository names — so the
/// answer follows from the image and from nothing else.
#[must_use]
pub fn performed(image: &str, name: &str, arguments: &[String]) -> Option<ProgramOutcome> {
    if name != UNAME_PROGRAM || !carries(image, UNAME_PROGRAM) {
        return None;
    }
    uname_output(image, arguments).map(|written| ProgramOutcome {
        status: 0,
        output: vec![written],
    })
}

/// The line `uname` writes for `arguments` on `image`, or `None` for an invocation this
/// environment answers nothing for.
///
/// `uname` with no option "write[s] the operating system name", which is the kernel every
/// managed image is built on, and `-m` writes "the machine (hardware) type", which is the
/// architecture the image's own repository names. An invocation asking for anything else —
/// the kernel release, the version string, the host's name — asks for something this
/// environment has nothing to take from, so nothing is written for it.
fn uname_output(image: &str, arguments: &[String]) -> Option<String> {
    match arguments {
        [] => Some(KERNEL_NAME.to_string()),
        [option] if KERNEL_NAME_OPTIONS.contains(&option.as_str()) => {
            Some(KERNEL_NAME.to_string())
        }
        [option] if MACHINE_OPTIONS.contains(&option.as_str()) => Some(machine_of(image)),
        // Every other invocation is one nothing here answers: this environment has nothing
        // to take a kernel release or a host name from.
        _ => None,
    }
}

/// The machine `image` is built for, read off the image's own name.
fn machine_of(image: &str) -> String {
    if image.contains(AARCH64_MACHINE) {
        AARCH64_MACHINE.to_string()
    } else {
        X86_64_MACHINE.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a managed image carries the tools its documentation lists, and an image this
    /// environment knows no filesystem of carries none; `uname` answers what the image it
    /// runs on IS.
    ///
    /// The rows differ along what the rule generalises over: the image (each managed family,
    /// and one outside the catalog), and the tool asked for (a CLI, a runtime's interpreter,
    /// a package manager, a utility, and a name no image carries).
    #[test]
    fn a_managed_image_carries_the_tools_it_documents() {
        // (case, the image, the tool, whether the image carries it)
        let rows: [(&str, &str, &str, bool); 9] = [
            ("the version control client", "aws/codebuild/standard:7.0", "git", true),
            ("the AWS CLI", "aws/codebuild/standard:7.0", "aws", true),
            (
                "a runtime's interpreter",
                "aws/codebuild/amazonlinux-x86_64-standard:5.0",
                "python3",
                true,
            ),
            (
                "a package manager",
                "aws/codebuild/amazonlinux2-aarch64-standard:3.0",
                "npm",
                true,
            ),
            ("a utility of the image", "aws/codebuild/standard:5.0", "jq", true),
            (
                "a name no managed image carries",
                "aws/codebuild/standard:7.0",
                "terraform",
                false,
            ),
            (
                "an image outside the catalog carries no toolchain",
                "public.ecr.aws/docker/library/ubuntu:22.04",
                "git",
                false,
            ),
            ("an image named by nothing", "", "git", false),
            ("a Windows image", "aws/codebuild/windows-base:2019-3.0", "aws", false),
        ];
        for (case, image, tool, carried) in rows {
            assert_eq!(
                carries(image, tool),
                carried,
                "case {case:?}: expected carries({image:?}, {tool:?}) to be {carried}"
            );
        }

        // What `uname` answers on an image is that image's own kernel and machine.
        let rows: [(&str, &str, &[&str], Option<&str>); 6] = [
            ("the kernel by default", "aws/codebuild/standard:7.0", &[], Some("Linux")),
            ("the kernel by option", "aws/codebuild/standard:7.0", &["-s"], Some("Linux")),
            (
                "the machine of an x86-64 image",
                "aws/codebuild/amazonlinux-x86_64-standard:5.0",
                &["-m"],
                Some("x86_64"),
            ),
            (
                "the machine of an aarch64 image",
                "aws/codebuild/amazonlinux-aarch64-standard:3.0",
                &["-m"],
                Some("aarch64"),
            ),
            (
                "an option this environment has nothing to answer with",
                "aws/codebuild/standard:7.0",
                &["-r"],
                None,
            ),
            (
                "an image this environment knows no filesystem of",
                "public.ecr.aws/docker/library/ubuntu:22.04",
                &[],
                None,
            ),
        ];
        for (case, image, arguments, expected) in rows {
            let arguments: Vec<String> = arguments.iter().map(|word| (*word).to_string()).collect();
            let answered = performed(image, UNAME_PROGRAM, &arguments);
            let written = answered
                .as_ref()
                .and_then(|outcome| outcome.output.first().map(String::as_str));
            assert_eq!(
                written, expected,
                "case {case:?}: expected {expected:?}, got {written:?}"
            );
        }
    }
}
