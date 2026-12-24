//! `lib/tailscale.ts`: the guide's steps and the line each need reads as.

use crate::wire::Need;

/// Tailscale's admin page for HTTPS certificates, where `tailscale serve`
/// named no page of its own.
pub const DNS_PAGE: &str = "https://login.tailscale.com/admin/dns";
pub const DOWNLOAD: &str = "https://tailscale.com/download";

pub struct Step {
    pub text: &'static str,
    /// A label, and the page it opens.
    pub links: &'static [(&'static str, &'static str)],
}

const MAC: &str = "https://tailscale.com/download/mac";
const WINDOWS: &str = "https://tailscale.com/download/windows";

/// Tailscale setup, step by step: the server and every device that connects
/// to it must be on one tailnet, so the steps name both. The docs carry the
/// same steps (reference/remote-access.mdx); change them together.
pub const GUIDE: [Step; 5] = [
    Step {
        text: "Install Tailscale on this server",
        links: &[
            ("Mac", MAC),
            ("Linux", "https://tailscale.com/download/linux"),
            ("Windows", WINDOWS),
        ],
    },
    Step {
        text: "Install it on each device you connect from",
        links: &[
            ("iPhone", "https://tailscale.com/download/ios"),
            ("Android", "https://tailscale.com/download/android"),
            ("Mac", MAC),
            ("Windows", WINDOWS),
        ],
    },
    Step {
        text: "Sign in to the same tailnet on all of them",
        links: &[],
    },
    Step {
        text: "Turn on HTTPS certificates for the tailnet",
        links: &[("DNS settings", DNS_PAGE)],
    },
    Step {
        text: "Pick Tailscale here, then pair each device from its QR",
        links: &[],
    },
];

/// The row's label for what Tailscale still wants on the server.
pub fn need_line(need: &Need) -> String {
    match need {
        Need::Install { .. } => "Tailscale isn't installed".into(),
        Need::Start { .. } => "Tailscale isn't running".into(),
        Need::SignIn { .. } => "Signed out of Tailscale".into(),
        Need::Https { .. } => "HTTPS certificates are off for this tailnet".into(),
        Need::Operator { .. } => "Dray can't run tailscale serve".into(),
        Need::Taken { target } => format!("Tailscale already serves {target}"),
    }
}

/// What the row's button does.
#[derive(Debug, PartialEq)]
pub enum Does {
    /// `remote_access_fix`, on the server itself.
    Fix,
    Open(String),
}

/// The row's button, by its label, or else the line to run there.
#[derive(Debug, PartialEq)]
pub enum Way {
    Button(&'static str, Does),
    Command(String),
    Nothing,
}

/// How a need is met: Dray does it where it can, else a page or a command.
pub fn way(need: &Need) -> Way {
    let page = |url: &Option<String>, or: &str| Does::Open(url.clone().unwrap_or_else(|| or.into()));
    match need {
        Need::Install { fix: true } => Way::Button("Install Tailscale", Does::Fix),
        Need::Install { fix: false } => Way::Button("Download", Does::Open(DOWNLOAD.into())),
        Need::Start { fix: true } => Way::Button("Start Tailscale", Does::Fix),
        Need::Start { fix: false } => Way::Nothing,
        Need::SignIn { url: Some(url), .. } if !url.is_empty() => Way::Button("Sign in", Does::Open(url.clone())),
        Need::SignIn { fix: true, .. } => Way::Button("Sign in", Does::Fix),
        Need::SignIn { .. } => Way::Command("sudo tailscale set --operator=$USER && sudo tailscale up".into()),
        Need::Https { url } => Way::Button("Turn on", page(url, DNS_PAGE)),
        Need::Operator { user } => {
            let user = if user.is_empty() { "$USER" } else { user };
            Way::Command(format!("sudo tailscale set --operator={user}"))
        }
        Need::Taken { .. } => Way::Command("tailscale serve --https=443 off".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_links_every_platform_to_tailscales_own_download_page() {
        let urls: Vec<_> = GUIDE.iter().flat_map(|s| s.links).map(|(_, url)| *url).collect();
        assert!(urls.contains(&"https://tailscale.com/download/ios"));
        assert!(urls.contains(&"https://tailscale.com/download/android"));
        assert!(urls.iter().all(|url| url.starts_with("https://")));
    }

    #[test]
    fn need_line_names_what_an_existing_handler_serves() {
        let taken = Need::Taken {
            target: "http://127.0.0.1:3000".into(),
        };
        assert_eq!(need_line(&taken), "Tailscale already serves http://127.0.0.1:3000");
        assert_eq!(need_line(&Need::Install { fix: false }), "Tailscale isn't installed");
    }

    #[test]
    fn a_need_dray_cannot_meet_is_a_page_or_a_command() {
        let signed_out = |fix, url: Option<&str>| Need::SignIn {
            fix,
            url: url.map(str::to_string),
        };
        assert_eq!(
            way(&signed_out(true, Some("https://login"))),
            Way::Button("Sign in", Does::Open("https://login".into()))
        );
        assert_eq!(way(&signed_out(true, None)), Way::Button("Sign in", Does::Fix));
        assert!(matches!(way(&signed_out(false, None)), Way::Command(_)));
        assert_eq!(
            way(&Need::Https { url: None }),
            Way::Button("Turn on", Does::Open(DNS_PAGE.into()))
        );
        assert_eq!(
            way(&Need::Operator { user: String::new() }),
            Way::Command("sudo tailscale set --operator=$USER".into())
        );
        assert_eq!(way(&Need::Start { fix: false }), Way::Nothing);
    }
}
