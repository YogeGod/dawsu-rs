use super::*;

#[test]
fn help_links_are_allowlisted_and_non_https_urls_are_rejected() {
    for link in [HelpLink::Wiki, HelpLink::Faq, HelpLink::BugReport] {
        assert!(validate_external_url(link.url()).is_ok());
    }
    for rejected in [
        "http://github.com/YogeGod/dawsu-rs/wiki",
        "file:///C:/Windows/System32/cmd.exe",
        "javascript:alert(1)",
        "https://",
        "https://github.com/YogeGod/dawsu-rs/wiki with space",
        "https://github.com/YogeGod/dawsu-rs/wiki\r\n",
    ] {
        assert!(open_external_url(rejected).is_err(), "expected rejection for {rejected}");
    }
}
