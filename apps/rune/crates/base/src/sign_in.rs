//! What the sign-in gate, onboarding and Settings' account card all read (`lib/signInGate.ts`).

/// Set once a reader has been through onboarding to the sign-in page, or signed
/// in at all, so onboarding plays once.
pub const ONBOARDED: &str = "dray.onboarded";
/// Set while this app has been signed in, so the next launch draws the app at once
/// and a sign-in that later vanishes reads as "You've been signed out".
pub const SIGNED_IN: &str = "dray.signedIn";

/// Whether the sign-in gate stands in front of the app (#1330). A release build
/// always gates. A dev build skips it, unless `VITE_DRAY_SIGN_IN=1`.
pub fn gates_sign_in() -> bool {
    gates(
        cfg!(debug_assertions),
        std::env::var("VITE_DRAY_SIGN_IN").ok().as_deref(),
    )
}

fn gates(dev: bool, opt_in: Option<&str>) -> bool {
    !dev || opt_in == Some("1")
}

/// `signInGate.test.ts`, "gatesSignIn".
#[cfg(test)]
mod tests {
    use super::gates;

    #[test]
    fn gates_a_release_build() {
        assert!(gates(false, None));
    }

    #[test]
    fn gates_a_release_build_whatever_the_opt_in_says() {
        assert!(gates(false, Some("0")));
    }

    #[test]
    fn skips_the_gate_in_a_dev_build() {
        assert!(!gates(true, None));
    }

    #[test]
    fn gates_a_dev_build_that_opts_in() {
        assert!(gates(true, Some("1")));
    }
}
