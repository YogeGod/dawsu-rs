use super::*;

#[test]
fn the_list_links_only_to_the_makers_own_pages() {
    let plugins: Vec<_> = LIST.iter().flat_map(|(_, plugins)| *plugins).collect();
    for plugin in &plugins {
        dawsu_application::folders::validate_external_url(plugin.page).unwrap();
        assert!(!plugin.about.is_empty() && !plugin.maker.is_empty(), "{}", plugin.name);
    }
    let pages: std::collections::BTreeSet<_> = plugins.iter().map(|plugin| plugin.page).collect();
    assert_eq!(pages.len(), plugins.len());
}
