//! What the bot calls the reader (`lib/readerName.ts`).

use serde::Deserialize;
use ui_base::dray_core::dray_account::DrayUser;

/// Their GitHub profile, as the tracker connection has it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubProfile {
    pub user_id: String,
    pub user_name: String,
}

/// The first name on their Dray account, and only where they skipped signing
/// in, the one on their GitHub profile. A profile with no name set answers its
/// login, which nobody goes by unasked, so that reads as none.
pub fn reader_name(account: Option<&DrayUser>, github: Option<&GithubProfile>) -> Option<String> {
    if let Some(account) = account {
        let before = account.name.split('@').next().unwrap_or_default();
        return first_word(before).or_else(|| account.username.clone());
    }
    let github = github.filter(|g| g.user_name.trim().to_lowercase() != g.user_id.to_lowercase())?;
    first_word(&github.user_name)
}

fn first_word(name: &str) -> Option<String> {
    name.split_whitespace().next().map(str::to_string)
}

/// `readerName.test.ts`, case for case.
#[cfg(test)]
mod tests {
    use super::*;

    fn user(name: &str) -> DrayUser {
        DrayUser {
            id: "u".into(),
            name: name.into(),
            email: None,
            username: None,
            github_login: None,
            image: None,
            providers: Vec::new(),
        }
    }

    fn gh(user_name: &str) -> GithubProfile {
        GithubProfile {
            user_id: "maya-k".into(),
            user_name: user_name.into(),
        }
    }

    fn named(account: Option<DrayUser>, github: Option<GithubProfile>) -> Option<String> {
        reader_name(account.as_ref(), github.as_ref())
    }

    #[test]
    fn takes_the_dray_accounts_first_name_over_githubs() {
        let name = named(Some(user("Maya Kowalski")), Some(gh("Someone Else")));
        assert_eq!(name.as_deref(), Some("Maya"));
    }

    #[test]
    fn keeps_a_signed_in_accounts_name_even_where_it_is_the_github_login() {
        let account = DrayUser {
            github_login: Some("maya-k".into()),
            ..user("maya-k")
        };
        let name = named(Some(account), Some(gh("Maya Kowalski")));
        assert_eq!(name.as_deref(), Some("maya-k"));
    }

    #[test]
    fn drops_an_emails_domain_and_falls_to_the_username_for_an_empty_name() {
        assert_eq!(named(Some(user("maya@pennant.dev")), None).as_deref(), Some("maya"));
        let nameless = DrayUser {
            username: Some("maya".into()),
            ..user(" ")
        };
        assert_eq!(named(Some(nameless), None).as_deref(), Some("maya"));
    }

    #[test]
    fn uses_githubs_name_only_with_no_dray_account() {
        assert_eq!(named(None, Some(gh("Maya Kowalski"))).as_deref(), Some("Maya"));
    }

    #[test]
    fn reads_a_github_profile_naming_only_its_login_as_no_name() {
        assert_eq!(named(None, Some(gh("maya-k"))), None);
        assert_eq!(named(None, None), None);
    }
}
