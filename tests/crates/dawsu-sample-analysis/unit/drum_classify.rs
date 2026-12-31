use super::*;

/// Numbers measured from real kit sounds; the old rules got every sound marked `*` wrong.
#[test]
#[rustfmt::skip]
fn real_kit_sounds_get_their_own_drum() {
    type Row = (&'static str, &'static str, [f32; 14]);
    const SOUNDS: [Row; 21] = [
        ("kick", "Kick", [49.89, 0.9043, 0.09097, 0.004261, 0.0004381, 0.0000642, 70.63, 64.6, 0.1089, 0.008163, 3.0, 2.772, 0.001763, 0.008775]),
        ("clicky kick", "Kick", [94.78, 0.9293, 0.04838, 0.005868, 0.014, 0.002489, 134.8, 43.07, 0.3241, 0.02086, 4.0, 2.447, 0.007984, 0.01974]),
        ("rim shot", "Snare", [59.86, 0.001375, 0.1064, 0.7096, 0.1553, 0.02727, 1516.0, 387.6, 0.1324, 0.09252, 1.0, 9.458, 0.6502, 0.1141]),
        ("ringing snare", "Snare", [349.2, 0.03376, 0.3331, 0.4223, 0.1669, 0.04398, 1385.0, 387.6, 0.2521, 0.08662, 2.0, 3.834, 0.3155, 0.1024]),
        ("bright snare", "Snare", [199.5, 0.001519, 0.3947, 0.05869, 0.2665, 0.2786, 3600.0, 236.9, 0.6894, 0.1578, 1.0, 5.486, 0.7941, 0.234]),
        ("high tom*", "Tom", [498.9, 0.0004157, 0.9588, 0.03753, 0.002809, 0.0004459, 201.0, 172.3, 0.1026, 0.01224, 1.0, 2.56, 0.003275, 0.008775]),
        ("low tom*", "Tom", [354.2, 0.4042, 0.5725, 0.01582, 0.006251, 0.00129, 149.8, 129.2, 0.2792, 0.03129, 4.0, 2.663, 0.006322, 0.02303]),
        ("noisy floor tom*", "Tom", [868.0, 0.0009645, 0.9895, 0.004991, 0.002842, 0.001659, 163.3, 129.2, 0.4321, 0.01542, 1.0, 3.691, 0.002982, 0.008775]),
        ("deep tom*", "Tom", [299.3, 0.8401, 0.1564, 0.002486, 0.0008425, 0.0001847, 95.43, 86.13, 0.1654, 0.02041, 6.0, 3.463, 0.001306, 0.004388]),
        ("clap*", "Clap", [54.88, 0.0002769, 0.1709, 0.4061, 0.3378, 0.08493, 2421.0, 215.3, 0.3044, 0.1651, 1.0, 11.36, 0.9057, 0.2026]),
        ("low clap*", "Clap", [74.83, 0.0003207, 0.09323, 0.3592, 0.3267, 0.2205, 3698.0, 236.9, 0.5233, 0.1868, 1.0, 6.812, 0.7858, 0.245]),
        ("closed hat", "Hat", [174.6, 0.0001473, 0.004732, 0.02287, 0.1843, 0.7879, 9393.0, 430.7, 0.4434, 0.4263, 2.0, 6.351, 0.9829, 0.449]),
        ("open hat*", "Hat", [628.6, 0.00008185, 0.007301, 0.04518, 0.2189, 0.7285, 8531.0, 409.1, 0.4233, 0.4127, 3.0, 5.316, 0.9646, 0.3938]),
        ("washy open hat*", "Hat", [848.1, 0.00006666, 0.01687, 0.1399, 0.2815, 0.5616, 7347.0, 516.8, 0.5035, 0.3392, 3.0, 4.516, 0.8893, 0.3697]),
        ("pedal hat*", "Hat", [104.8, 0.01789, 0.4488, 0.02624, 0.1189, 0.3881, 4932.0, 258.4, 0.5319, 0.2866, 1.0, 7.879, 0.4574, 0.3097]),
        ("crash", "Cymbal", [893.0, 0.00009945, 0.06129, 0.2276, 0.5466, 0.1645, 3800.0, 430.7, 0.355, 0.1968, 2.0, 4.359, 0.8459, 0.2135]),
        ("roomy crash*", "Cymbal", [1412.0, 0.0002038, 0.4164, 0.2453, 0.2805, 0.0576, 1903.0, 387.6, 0.2329, 0.1306, 2.0, 4.187, 0.5348, 0.136]),
        ("dark crash*", "Cymbal", [1177.0, 0.0006673, 0.1186, 0.4675, 0.3397, 0.07351, 2108.0, 409.1, 0.3005, 0.1628, 3.0, 4.712, 0.5479, 0.1444]),
        ("short china*", "Cymbal", [364.2, 0.00002552, 0.004351, 0.05374, 0.5266, 0.4153, 5796.0, 495.3, 0.5699, 0.2658, 2.0, 5.074, 0.9746, 0.2808]),
        ("ride bow", "Cymbal", [798.2, 0.00002317, 0.04402, 0.04652, 0.1239, 0.7856, 9227.0, 301.5, 0.2948, 0.458, 1.0, 8.633, 0.9251, 0.3993]),
        ("ride bell", "Cymbal", [738.3, 0.00001505, 0.04519, 0.07366, 0.6475, 0.2336, 4967.0, 215.3, 0.2562, 0.2776, 1.0, 14.54, 0.925, 0.2537]),
    ];
    for (name, drum, v) in SOUNDS {
        let features = AcousticFeatures {
            decay_ms: v[0], sub_low: v[1], low_mid: v[2], mid: v[3], high_mid: v[4], high: v[5], centroid_hz: v[6],
            peak_hz: v[7], flatness: v[8], zcr: v[9], clap_peaks: v[10] as usize, crest_factor: v[11], tail_wire: v[12], tail_zcr: v[13],
        };
        assert_eq!(classify_sample_tag("x", Some(features)), drum, "{name}");
    }
}

#[test]
#[rustfmt::skip]
fn acoustic_rules_recognize_kit_articulations() {
    type Row = (&'static str, &'static str, [f32; 14]);
    const SOUNDS: [Row; 8] = [
        ("electronic kick*", "Kick", [164.6, 0.06448, 0.9238, 0.008363, 0.002117, 0.001284, 161.6, 129.2, 0.2728, 0.03991, 4.0, 2.073, 0.001163, 0.009506]),
        ("low ringing floor tom*", "Tom", [987.8, 0.9359, 0.06014, 0.002319, 0.001462, 0.0001857, 86.0, 64.6, 0.1681, 0.01678, 7.0, 2.742, 0.001149, 0.004753]),
        ("cut floor tom*", "Tom", [39.91, 0.8269, 0.1701, 0.001958, 0.0008961, 0.0001888, 92.67, 86.13, 0.1812, 0.01333, 7.0, 1.86, 0.001154, 0.003615]),
        ("open hat*", "OpenHat", [424.0, 0.00149, 0.004245, 0.2081, 0.1297, 0.6565, 8350.0, 495.3, 0.3567, 0.39274377, 2.0, 5.417, 0.948, 0.4099]),
        ("pedal chick", "PedalHat", [49.89, 0.009611, 0.2627, 0.09313, 0.1674, 0.4671, 6548.0, 301.5, 0.6357, 0.3389, 1.0, 4.682, 0.4294, 0.3438]),
        ("ride cup*", "Ride", [528.8, 0.0001132, 0.0332, 0.1178, 0.5738, 0.2751, 5098.0, 538.3, 0.182, 0.2803, 1.0, 6.519, 0.8934, 0.2377]),
        ("splash*", "Splash", [394.1, 0.0005337, 0.0003811, 0.1675, 0.1471, 0.6845, 6330.0, 947.5, 0.4054, 0.2571, 3.0, 4.857, 0.935, 0.309]),
        ("china*", "China", [848.1, 2.287e-05, 0.003333, 0.2151, 0.6141, 0.1674, 3854.0, 990.5, 0.3072, 0.1873, 2.0, 3.825, 0.9659, 0.1945]),
    ];
    for (name, drum, v) in SOUNDS {
        let features = AcousticFeatures {
            decay_ms: v[0], sub_low: v[1], low_mid: v[2], mid: v[3], high_mid: v[4], high: v[5], centroid_hz: v[6],
            peak_hz: v[7], flatness: v[8], zcr: v[9], clap_peaks: v[10] as usize, crest_factor: v[11], tail_wire: v[12], tail_zcr: v[13],
        };
        let actual = match classify_audio(features) {
            ClassifiedRole::Fixed(role) => role.label().replace(' ', ""),
            ClassifiedRole::GenericTom { .. } => "Tom".to_owned(),
        };
        assert_eq!(actual, drum, "{name}");
    }
}

#[test]
fn kit_names_identify_articulations() {
    for name in ["opening_01.wav", "that_chord.wav"] {
        assert!(name_hint(name).is_none(), "{name}");
    }
    for (name, label) in [
        ("Rack Tom 2", "Mid Tom"),
        ("T1-01.wav", "High Tom"),
        ("HHOpen.wav", "Open Hat"),
        ("HHClose.wav", "Closed Hat"),
        ("RideCup.wav", "Ride"),
        ("China", "China"),
        ("Splash", "Splash"),
        ("Hats Pedal Chick", "Pedal Hat"),
        ("Side Stick", "Side Stick"),
    ] {
        let Some(ClassifiedRole::Fixed(role)) = name_hint(name) else { panic!("{name}") };
        assert_eq!(role.label(), label, "{name}");
    }
}

#[test]
fn media_keeps_osu_claps_only_when_audio_is_unavailable() {
    let clip = AudioClip { samples: (0..4410).map(|i| (i as f32 * 0.008).sin()).collect(), sample_rate: 44100, channels: 1 };
    assert_eq!(classify_sample_tag("soft-hitclap.wav", None), "Clap");
    assert_eq!(classify_sample_tag("soft-hitclap.wav", extract_features(&clip)), "Kick");
}

#[test]
fn unknown_titles_fall_through_to_the_filename() {
    assert_eq!(sample_tag(Some("Hats Pedal Chick"), "kick.wav", None), "Hat");
    assert_eq!(sample_tag(Some("Take 1"), "kick.wav", None), "Kick");
    assert_eq!(sample_tag(None, "soft-hitclap2.wav", None), "Clap");
    assert_eq!(sample_tag(None, "custom.wav", None), "Other");
}

#[test]
fn titles_are_whole_row_names() {
    for (title, tag) in [("Open 1", "Hat"), ("Hi-Hat 1/2 Open", "Hat"), ("14.5\" Snare", "Snare")] {
        assert_eq!(sample_tag(Some(title), "kick.wav", None), tag, "{title}");
    }
}

#[test]
fn only_drum_filenames_give_hints() {
    for name in ["synth_stack", "flame_01", "triangle_C4", "chord_block", "sustainpedal", "cc_01", "t1_piano", "ruff", "wires"] {
        assert!(name_hint(name).is_none(), "{name}");
    }
    for (name, role) in [
        ("rim_shot", DrumRole::Snare),
        ("rim-shot", DrumRole::Snare),
        ("T1-01", DrumRole::HighTom),
        ("Tom Low-Mid", DrumRole::MidTom),
        ("Rack Tom 3", DrumRole::MidTom),
    ] {
        assert!(matches!(name_hint(name), Some(ClassifiedRole::Fixed(r)) if r == role), "{name}");
    }
}

#[test]
fn tom_and_hat_filename_spellings() {
    let label = |hint| match hint {
        Some(ClassifiedRole::Fixed(role)) => role.label(),
        Some(ClassifiedRole::GenericTom { .. }) => "By pitch",
        None => "None",
    };
    for (expected, names) in [
        ("High Tom", &["Hi Tom", "Hi_Tom_01", "Tom Hi", "HTom", "TomHi", "High Tom Low", "Rack Tom 1 Low"][..]),
        ("Floor Tom", &["LowTom", "LoTom", "LTom", "TomLow", "Low Tom", "Tom Low", "Lo Tom"]),
        ("By pitch", &["Toms", "Toms_02", "Tom", "Tom 1"]),
        ("Mid Tom", &["Rack Tom 02", "Rack_Tom_03"]),
        ("Open Hat", &["HH Open", "HH_Open_01", "Open HH", "HH Loose", "HiHat_Loose"]),
        ("Pedal Hat", &["HH Foot", "Foot Hat", "HH_Pedal2", "Pedal1", "HiHat_Foot"]),
        ("None", &["custom", "bottom", "phantom", "atom", "sustainpedal"]),
    ] {
        for name in names {
            assert_eq!(label(name_hint(&format!("{name}.wav"))), expected, "{name}");
            if name.starts_with("Rack") || expected == "Floor Tom" {
                assert_eq!(label(title_hint(name)), expected, "title {name}");
            }
        }
    }
}
