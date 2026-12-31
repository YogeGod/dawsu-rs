use super::*;

fn picture() -> Arc<ColorImage> {
    Arc::new(ColorImage::filled([16, 9], egui::Color32::from_rgb(9, 9, 9)))
}

#[test]
fn the_thumbnail_cache_keeps_the_24_most_recently_drawn() {
    let ctx = egui::Context::default();
    let mut cache = ThumbCache::default();
    for i in 0..30 {
        assert!(cache.want(&format!("k{i}")), "k{i} is asked once");
        assert!(!cache.want(&format!("k{i}")), "and not twice while it is on its way");
        cache.insert(&ctx, format!("k{i}"), picture());
        assert!(cache.len() <= THUMB_CACHE_CAP);
    }
    assert_eq!(cache.len(), THUMB_CACHE_CAP);
    assert!(cache.get("k5").is_none(), "the oldest six were dropped");
    assert!(cache.get("k6").is_some());
    cache.insert(&ctx, "k30".into(), picture());
    assert!(cache.get("k6").is_some(), "k6 was drawn last, so k7 went instead");
    assert!(cache.get("k7").is_none());
    assert!(cache.want("k7"), "a dropped thumbnail is asked again when it shows");
    assert!(!cache.want("k29"), "a cached one is not");
}
