use super::*;
use cpal::HostId;

#[test]
fn only_the_default_follows_the_running_sound_server() {
    assert_eq!(selected_host(None, None).unwrap(), None);
    assert_eq!(selected_host(Some("hw:0,0"), None).unwrap(), Some(HostId::Alsa));
    assert_eq!(selected_host(None, Some("alsa:hw:0,0")).unwrap(), Some(HostId::Alsa));
    assert_eq!(selected_host(None, Some("pipewire:output_default")).unwrap(), Some(HostId::PipeWire));
    assert!(selected_host(None, Some("invalid")).is_err());
}

#[test]
fn names_distinguish_pipewire_nodes_from_legacy_alsa_devices() {
    let name = output_name(HostId::PipeWire, "Speakers");
    assert_ne!(name, output_name(HostId::Alsa, "Speakers"));
    assert_eq!(selected_host(Some(&name), None).unwrap(), Some(HostId::PipeWire));
}
