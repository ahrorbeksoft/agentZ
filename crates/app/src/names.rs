//! Names in a sentence: "This Mac, devbox1 and proton".

/// "proton", "This Mac and proton", "This Mac, devbox1 and proton".
pub(crate) fn join_names(names: &[impl AsRef<str>]) -> String {
    match names {
        [] => String::new(),
        [one] => one.as_ref().to_string(),
        [rest @ .., last] => format!(
            "{} and {}",
            rest.iter()
                .map(AsRef::as_ref)
                .collect::<Vec<_>>()
                .join(", "),
            last.as_ref()
        ),
    }
}

/// "Devbox 1 sets its own.", for the machines or accounts that don't take what's shared.
pub(crate) fn sets_its_own(names: &[impl AsRef<str>]) -> Option<String> {
    match names.len() {
        0 => None,
        1 => Some(format!("{} sets its own.", join_names(names))),
        _ => Some(format!("{} set their own.", join_names(names))),
    }
}
