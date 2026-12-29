use super::*;

#[test]
fn a_held_modifier_leaves_for_the_system_browser() {
    assert!(!open_link("https://x.com", false, None).external);
    assert!(open_link("https://x.com", true, None).external);
    let outside = open_link_outside("http://localhost:3000", Some("vps".into()));
    assert!(outside.external);
    assert_eq!(outside.from.as_deref(), Some("vps"));
}

#[test]
fn an_answer_shuts_the_dialog() {
    let mut question = LinkQuestion::default();
    assert_eq!(question.resolve(true), None);

    question.ask("https://x.com");
    assert_eq!(question.pending(), Some("https://x.com"));
    assert_eq!(question.resolve(true), Some(open_link("https://x.com", true, None)));
    assert_eq!(question.pending(), None);

    question.ask("https://x.com");
    question.dismiss();
    assert_eq!(question.resolve(false), None);
}
