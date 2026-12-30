//! Ubuntu, since 24.04, lets a program make the walls of a sandbox (a user namespace) only when it has a profile in AppArmor.
//! `demido sandbox allow` writes Demido's, as Ubuntu's own are for the browsers and Flatpak: it allows that one thing and
//! restricts nothing. The desktop app's package does it when it is installed.

use std::path::{Path, PathBuf};

const PROFILES: &str = "/etc/apparmor.d";

/// Whether this system has that rule.
fn only_known_programs() -> bool {
    std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns").is_ok_and(|on| on.trim() == "1")
}

/// Whether it has, and this Demido has no profile yet: what it starts makes no walls either.
pub(crate) fn asks_for_a_profile() -> bool {
    let has_none = |profile: String| profile.trim_end_matches(['\n', '\0']) == "unconfined";
    only_known_programs() && std::fs::read_to_string("/proc/self/attr/current").map_or(true, has_none)
}

/// What a person does about it, once.
pub(crate) fn how_to_allow() -> String {
    let me = std::env::current_exe().map_or_else(|_| "demido".to_string(), |me| format!("\"{}\"", me.display()));
    format!("Allow it to Demido once, in a terminal: sudo {me} sandbox allow. Then start Demido again.")
}

/// The profile's name and what is in it. A name of its own for each place a Demido may be in.
fn profile(program: &Path) -> Result<(String, String), String> {
    let path = program.to_str().filter(|p| p.starts_with('/') && !p.contains(['*', '?', '[', ']', '{', '}', '^', '@', '"', '\\', '\n']));
    let Some(path) = path else { return Err(format!("{} has a sign in its name that a profile cannot have: put Demido in another folder.", program.display())) };
    let name = if path == "/usr/bin/demido" {
        "demido".to_string()
    } else {
        use sha2::Digest;
        format!("demido-{}", sha2::Sha256::digest(path.as_bytes()).iter().take(4).map(|b| format!("{b:02x}")).collect::<String>())
    };
    let text = format!(
        "# Demido shuts the programs of a model in a sandbox (bubblewrap), which begins with a user namespace. This system allows\n\
         # those only to programs with a profile. This one allows that and restricts nothing. Written by `demido sandbox allow`.\n\
         abi <abi/4.0>,\n\
         include <tunables/global>\n\n\
         profile {name} \"{path}\" flags=(unconfined) {{\n  userns,\n\n  include if exists <local/{name}>\n}}\n"
    );
    Ok((name, text))
}

/// `demido sandbox allow`: writes the profile of the program at `program` and has the system take it. What was done, or why not.
pub fn allow(program: &Path) -> Result<String, String> {
    if !only_known_programs() {
        return Ok("Nothing to allow: this system lets every program make a sandbox.".into());
    }
    let (name, text) = profile(program)?;
    let file = PathBuf::from(PROFILES).join(&name);
    std::fs::write(&file, text).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("Only an administrator can do this: sudo \"{}\" sandbox allow", program.display()),
        _ => format!("{} could not be written: {e}", file.display()),
    })?;
    let taken = std::process::Command::new("apparmor_parser").args(["-r", "-T", "-W"]).arg(&file).env("PATH", "/usr/sbin:/sbin:/usr/bin:/bin").output();
    let why = match taken {
        Ok(out) if out.status.success() => return Ok("Allowed: Demido can make its sandbox. Start it again for it to know: demido restart".into()),
        Ok(out) => String::from_utf8_lossy(&out.stderr).trim().to_string(),
        Err(e) => e.to_string(),
    };
    // One the system does not take would be complained of at every start of the computer.
    let _ = std::fs::remove_file(&file);
    Err(format!("The system did not take the profile: {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_demido_has_a_profile_of_its_own_that_allows_one_thing() {
        let (name, text) = profile(Path::new("/usr/bin/demido")).unwrap();
        assert_eq!(name, "demido");
        assert!(text.contains("profile demido \"/usr/bin/demido\" flags=(unconfined) {\n  userns,\n"), "{text}");
        let (one, with_a_space) = profile(Path::new("/home/me/Demido Studio/demido")).unwrap();
        assert!(with_a_space.contains("\"/home/me/Demido Studio/demido\""), "{with_a_space}");
        assert_ne!(one, profile(Path::new("/opt/demido/demido")).unwrap().0);
        // What a profile would read as a pattern, and so for other programs too.
        for path in ["/home/me/*/demido", "/home/me/{a,b}/demido", "/tmp/a\"b/demido", "demido"] {
            assert!(profile(Path::new(path)).is_err(), "{path}");
        }
    }
}
