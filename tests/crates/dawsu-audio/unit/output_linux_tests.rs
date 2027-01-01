use super::*;
use cpal::HostId;

#[test]
fn a_chosen_linux_output_is_found_again_and_only_the_default_follows_the_sound_server() {
    assert_eq!(selected_host(None, None).unwrap(), None);
    assert_eq!(selected_host(Some("hw:0,0"), None).unwrap(), Some(HostId::Alsa));
    assert_eq!(selected_host(None, Some("alsa:hw:0,0")).unwrap(), Some(HostId::Alsa));
    assert_eq!(selected_host(None, Some("pipewire:output_default")).unwrap(), Some(HostId::PipeWire));
    assert!(selected_host(None, Some("invalid")).is_err());

    let name = output_name(HostId::PipeWire, "Speakers");
    assert_ne!(name, output_name(HostId::Alsa, "Speakers"));
    assert_eq!(selected_host(Some(&name), None).unwrap(), Some(HostId::PipeWire));
}
