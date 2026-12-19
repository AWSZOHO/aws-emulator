// SPDX-License-Identifier: CC0-1.0

//! What a bounded shell session reports about the MACHINE its program runs on: the one reading
//! of `uname` — and of the `arch` that is its machine field alone — for every emulated
//! workload whose own process asks what it is running on.
//!
//! # The rule this module implements
//!
//! "uname — return system name": the utility "write[s] the … information" its options select,
//! "in the following order: sysname nodename release version machine" for `-a`, each option
//! selecting one of those fields (`-s` the kernel name, `-n` "the name of this node", `-r` the
//! release, `-v` the version, `-m` "the name of the hardware type on which the system is
//! running"), with the GNU userland's three further fields after them (`-p` the processor type,
//! `-i` the hardware platform, `-o` the operating system). An invocation that selects no field
//! writes the kernel name, the utility's documented default.
//!
//! Which VALUES those fields carry is the caller's: a machine of this emulator answers out of
//! the record the control plane holds for it — the architecture it was placed on, the name it
//! answers to — so a program inside the machine and the API that describes it cannot disagree.
//! This module is only the reading of the invocation and the ORDER the selected fields are
//! written in, held once so two emulated machines cannot read one command line two ways.
//!
//! # Fail closed
//!
//! An option no field here is written for, an operand rather than an option, and a field the
//! caller holds no value for each answer `None` — a command the session could not run, rather
//! than a value nothing stands behind: a program that asks which machine it is on and is
//! answered a guess is worse off than one told the command does not exist.

/// The program a session reports the machine it runs on with.
pub const SYSTEM_NAME_PROGRAM: &str = "uname";

/// The program that reports that machine's instruction set alone: "arch is equivalent to
/// `uname -m`" (`arch(1)`).
pub const ARCHITECTURE_PROGRAM: &str = "arch";

/// ONE field of what `uname` reports, as the option that selects it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SystemField {
    /// `-s`: the kernel name, which is what an invocation selecting nothing writes.
    KernelName,
    /// `-n`: "the network node hostname".
    NodeName,
    /// `-r`: the kernel release.
    KernelRelease,
    /// `-v`: the kernel version.
    KernelVersion,
    /// `-m`: "the machine hardware name", which is the instruction set.
    Machine,
    /// `-p`: "the processor type".
    Processor,
    /// `-i`: "the hardware platform".
    Platform,
    /// `-o`: "the operating system".
    OperatingSystem,
}

/// The fields `uname -a` writes, in the order it writes them: "behave as though all of the
/// options -mnrsv were specified", with the three GNU fields after them.
pub const ALL_SYSTEM_FIELDS: &[SystemField] = &[
    SystemField::KernelName,
    SystemField::NodeName,
    SystemField::KernelRelease,
    SystemField::KernelVersion,
    SystemField::Machine,
    SystemField::Processor,
    SystemField::Platform,
    SystemField::OperatingSystem,
];

impl SystemField {
    /// The field the option letter `letter` selects, or `None` for a letter no field here is
    /// written for.
    #[must_use]
    pub fn of_letter(letter: char) -> Option<Self> {
        match letter {
            's' => Some(Self::KernelName),
            'n' => Some(Self::NodeName),
            'r' => Some(Self::KernelRelease),
            'v' => Some(Self::KernelVersion),
            'm' => Some(Self::Machine),
            'p' => Some(Self::Processor),
            'i' => Some(Self::Platform),
            'o' => Some(Self::OperatingSystem),
            _ => None,
        }
    }
}

/// The fields the invocation `arguments` asks for, in the order `uname` writes them — and
/// `None` for an invocation carrying an option this utility is not given.
///
/// An invocation selecting no field at all writes the kernel name, which is what the utility
/// writes when it is given no option. Each field is written once however many times it was
/// selected, and `-a` selects every one of them.
#[must_use]
pub fn selected_fields(arguments: &[String]) -> Option<Vec<SystemField>> {
    let mut selected: Vec<SystemField> = Vec::new();
    for argument in arguments {
        let letters = argument.strip_prefix('-').filter(|rest| !rest.is_empty())?;
        for letter in letters.chars() {
            if letter == 'a' {
                selected.extend(ALL_SYSTEM_FIELDS);
                continue;
            }
            selected.push(SystemField::of_letter(letter)?);
        }
    }
    if selected.is_empty() {
        return Some(vec![SystemField::KernelName]);
    }
    // The fields are written in the utility's own order, each one once.
    let mut written: Vec<SystemField> = ALL_SYSTEM_FIELDS
        .iter()
        .copied()
        .filter(|field| selected.contains(field))
        .collect();
    written.dedup();
    Some(written)
}

/// The LINE `uname` writes for `arguments` over a machine whose fields `value` answers: the
/// selected fields, in the utility's own order, joined by the single space it separates them
/// with.
///
/// `None` for an invocation this utility performs nothing of ([`selected_fields`]) and for one
/// selecting a field the machine holds no value for — a container that runs no kernel of its own
/// reports no kernel release, and nothing is invented for it.
///
/// `value` is taken as a trait OBJECT rather than as a generic: every caller answers out of a
/// record of its own, and one copy of this walk serves all of them.
#[must_use]
pub fn written_fields(
    arguments: &[String],
    value: &dyn Fn(SystemField) -> Option<String>,
) -> Option<String> {
    let fields = selected_fields(arguments)?;
    let mut written: Vec<String> = Vec::with_capacity(fields.len());
    for field in fields {
        written.push(value(field)?);
    }
    Some(written.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `arguments` as the owned words an invocation carries.
    fn words(arguments: &[&str]) -> Vec<String> {
        arguments.iter().map(|word| (*word).to_string()).collect()
    }

    /// RULE: each option selects the field it names, the fields are written in the utility's own
    /// order whatever order they were asked in, `-a` selects every one of them, an invocation
    /// selecting none writes the kernel name — and an option no field is written for, or a field
    /// the machine holds no value for, is an invocation this utility performs nothing of.
    #[test]
    fn each_option_selects_the_field_it_names_in_the_utilitys_own_order() {
        let held = |field: SystemField| match field {
            SystemField::KernelName => Some("Linux".to_string()),
            SystemField::NodeName => Some("node".to_string()),
            SystemField::Machine | SystemField::Processor | SystemField::Platform => {
                Some("aarch64".to_string())
            }
            SystemField::OperatingSystem => Some("GNU/Linux".to_string()),
            // The two fields this machine holds no value for.
            SystemField::KernelRelease | SystemField::KernelVersion => None,
        };
        // (case, the options, what it writes)
        let rows: [(&str, &[&str], Option<&str>); 9] = [
            ("no option at all", &[], Some("Linux")),
            ("the kernel name", &["-s"], Some("Linux")),
            ("the node name", &["-n"], Some("node")),
            ("the machine", &["-m"], Some("aarch64")),
            ("the processor", &["-p"], Some("aarch64")),
            ("the operating system", &["-o"], Some("GNU/Linux")),
            // Written in the utility's own order rather than the order they were asked in, and
            // each field once however many times it was named.
            ("several options in one word", &["-mns"], Some("Linux node aarch64")),
            ("the same field twice", &["-m", "-m"], Some("aarch64")),
            // A field this machine holds no value for, so the whole invocation is unperformed.
            ("a field with no value", &["-r"], None),
        ];
        for (case, options, expected) in rows {
            let written = written_fields(&words(options), &held);
            assert_eq!(
                written.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {written:?}"
            );
        }
        for (case, options) in [
            ("an option no field is written for", &["-z"][..]),
            ("an operand rather than an option", &["now"][..]),
            ("an empty option word", &["-"][..]),
        ] {
            let written = written_fields(&words(options), &held);
            assert!(
                written.is_none(),
                "case {case:?}: expected an invocation this utility performs nothing of, got \
                 {written:?}"
            );
        }
    }

    /// RULE: `-a` writes every field, in that same order, for a machine that holds them all.
    #[test]
    fn every_field_is_written_for_an_invocation_that_asks_for_all_of_them() {
        let held = |field: SystemField| {
            Some(match field {
                SystemField::KernelName => "Linux",
                SystemField::NodeName => "node",
                SystemField::KernelRelease => "6.1.0",
                SystemField::KernelVersion => "#1 SMP",
                SystemField::Machine | SystemField::Processor | SystemField::Platform => "x86_64",
                SystemField::OperatingSystem => "GNU/Linux",
            }
            .to_string())
        };
        let written = written_fields(&words(&["-a"]), &held);
        assert_eq!(
            written.as_deref(),
            Some("Linux node 6.1.0 #1 SMP x86_64 x86_64 x86_64 GNU/Linux"),
            "expected every field in the utility's own order, got {written:?}"
        );
    }
}
