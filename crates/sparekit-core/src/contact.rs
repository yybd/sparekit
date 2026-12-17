//! Writing to the people who make sparekit: a link that opens the user's own mail program
//! with the address and the subject filled in. Nothing is sent by sparekit, and nothing
//! about the machine's files goes into the message: the version, the system and where the
//! link was pressed, so a report can be placed.

use std::process::Command;

/// The one address. Mail from every surface goes here, told apart by its subject.
pub const ADDRESS: &str = "support@bdtech.app";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Topic {
    /// Something went wrong.
    Support,
    /// A rule that should be different, something missing, an idea.
    Feedback,
}

/// `sparekit <version> — Support`: the name first and in English in every language, so one
/// filter catches it.
pub fn subject(topic: Topic) -> String {
    let word = match topic {
        Topic::Support => "Support",
        Topic::Feedback => "Feedback",
    };
    format!("sparekit {} \u{2014} {word}", env!("CARGO_PKG_VERSION"))
}

/// The `mailto:` link. `via` is the surface: app, serve or mcp.
pub fn mailto(topic: Topic, hebrew: bool, via: &str) -> String {
    let ask = match (topic, hebrew) {
        (Topic::Support, false) => "What happened, and what did you expect?",
        (Topic::Support, true) => "מה קרה, ולמה ציפית?",
        (Topic::Feedback, false) => "What should sparekit do differently?",
        (Topic::Feedback, true) => "מה sparekit צריך לעשות אחרת?",
    };
    let via: String = via.chars().filter(|c| c.is_ascii_alphanumeric()).take(12).collect();
    let body = format!("{ask}\n\n\n\n--\nsparekit {} ({via}) · {}", env!("CARGO_PKG_VERSION"), system());
    format!("mailto:{ADDRESS}?subject={}&body={}", encode(&subject(topic)), encode(&body))
}

/// "macOS 15.2 · arm64". Read once: it doesn't change while sparekit runs.
fn system() -> &'static str {
    static S: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let os = Command::new("sw_vers").arg("-productVersion").output().ok().filter(|o| o.status.success());
        let os = os.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|v| !v.is_empty() && v.len() < 20);
        match os {
            Some(v) => format!("macOS {v} · {}", std::env::consts::ARCH),
            None => format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH),
        }
    })
}

/// Everything but letters, digits and `-._~` is escaped, so a mail program reads the link
/// the same way whatever it is given.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_names_the_app_and_nothing_of_the_machines_files() {
        for (topic, word) in [(Topic::Support, "Support"), (Topic::Feedback, "Feedback")] {
            for hebrew in [false, true] {
                let link = mailto(topic, hebrew, "app");
                let v = env!("CARGO_PKG_VERSION");
                assert!(link.starts_with(&format!("mailto:{ADDRESS}?subject=sparekit%20{v}%20%E2%80%94%20{word}&body=")), "{link}");
                // One address, and nothing a mail program could read as a second field.
                assert_eq!(link.matches('@').count(), 1);
                assert_eq!(link.matches('?').count(), 1);
                assert_eq!(link.matches('&').count(), 1);
                assert!(link.is_ascii() && !link.contains(' ') && !link.contains('('), "{link}");
                let home = std::env::var("HOME").unwrap_or_default();
                assert!(home.is_empty() || !link.contains(&encode(&home)), "the home folder is in the link");
                assert!(!link.to_lowercase().contains("%2fusers%2f"));
            }
        }
        // Where it was pressed is a word, whatever is passed.
        assert!(mailto(Topic::Support, false, "a&cc=x@y.z").contains("%28acc"));
    }
}
