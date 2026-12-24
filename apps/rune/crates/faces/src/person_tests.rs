use super::*;

#[test]
fn a_noreply_address_names_its_account() {
    let url = avatar_url(" 583231+octocat@users.noreply.github.com ").unwrap();
    assert_eq!(url, "https://avatars.githubusercontent.com/u/583231?s=48");
    assert_eq!(avatar_url("583231+octocat@USERS.NoReply.GitHub.com"), Some(url));
}

#[test]
fn any_other_address_goes_to_gravatar() {
    // Gravatar's own documented example.
    let hash = "84059b07d4be67b806386c0aad8070a23f18836bbaae342275dc0a83414c32ee";
    let url = format!("https://gravatar.com/avatar/{hash}?s=48&d=404");
    assert_eq!(avatar_url(" MyEmailAddress@example.com "), Some(url));
    for not_an_account in [
        "octocat@users.noreply.github.com",
        "x1+octocat@users.noreply.github.com",
        "1+@users.noreply.github.com",
        "1+a@b@users.noreply.github.com",
    ] {
        assert!(
            avatar_url(not_an_account).unwrap().contains("gravatar"),
            "{not_an_account}"
        );
    }
}

#[test]
fn no_address_has_no_picture() {
    assert_eq!(avatar_url("  "), None);
}

#[test]
fn a_picture_that_decodes_covers_and_one_that_does_not_leaves_the_initial() {
    let png = Pixels::from_rgba(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255])
        .to_png()
        .unwrap();
    let into = Pixels::new();
    show(b"not a picture".to_vec(), &into);
    assert_eq!(into.size(), (0, 0));
    show(png, &into);
    assert_eq!(into.size(), (2, 1));
}
