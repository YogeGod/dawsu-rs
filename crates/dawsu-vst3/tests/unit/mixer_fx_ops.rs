use super::*;
use std::sync::atomic::Ordering;

#[test]
fn what_the_user_changes_while_an_effect_loads_counts() {
    let (mut fx, mut vst3) = (MixerFxManager::default(), Vst3Manager::new());
    let slot = |id: &str| -> FxSlotConfig {
        serde_json::from_str(&format!(r#"{{"slot_id":"{id}","plugin_path":"C:/Gone.vst3","name":"Gone","state_a_b64":"YQ=="}}"#)).unwrap()
    };
    let strip = "master".to_owned();
    let saved = MixerFxSession { strips: [(strip.clone(), vec![slot("fx-1"), slot("fx-2")])].into() };
    let loading = fx.begin_restore_session(Some(saved), &mut vst3);
    assert_eq!(loading.len(), 2);
    fx.set_bypass(&mut vst3, &strip, "fx-1", true).unwrap();
    fx.set_wet_dry(&mut vst3, &strip, "fx-1", 0.25).unwrap();
    fx.remove_insert(&strip, "fx-2").unwrap();

    let outcomes = loading.into_iter().map(|slot| (slot, Err("the file is gone".to_owned()))).collect();
    assert!(fx.finish_spawned_restore_slots(outcomes, &mut vst3));
    let runtime = &fx.live["fx-1"].runtime;
    assert!(runtime.bypassed.load(Ordering::Relaxed), "it was turned off while it loaded");
    assert_eq!(f32::from_bits(runtime.wet_dry_bits.load(Ordering::Relaxed)), 0.25);
    assert!(!fx.live.contains_key("fx-2"), "it was removed while it loaded");
}
