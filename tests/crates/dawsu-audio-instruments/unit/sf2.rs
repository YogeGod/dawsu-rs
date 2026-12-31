use super::*;

fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len() + 1);
    out.extend_from_slice(id);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn list(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(4 + body.len());
    payload.extend_from_slice(kind);
    payload.extend_from_slice(body);
    chunk(b"LIST", &payload)
}

fn fixed_str(s: &str, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    let copy = s.len().min(len);
    b[..copy].copy_from_slice(&s.as_bytes()[..copy]);
    b
}

fn build_minimal_sf2() -> Vec<u8> {
    build_sf2(&[0, 1], &[0], &[0, 2], &[(GEN_KEY_RANGE, u16::from_le_bytes([36, 84])), (GEN_SAMPLE_ID, 0)])
}

/// One preset over one instrument over one sample. `pbag_gens` / `ibag_gens` list each bag's
/// first generator index, terminal bag included; `pgen_insts` / `igens` exclude the terminal generator.
fn build_sf2(pbag_gens: &[u16], pgen_insts: &[u16], ibag_gens: &[u16], igens: &[(u16, u16)]) -> Vec<u8> {
    // 4800 frames of 440 Hz 16-bit PCM sine at 48 kHz.
    let mut smpl = Vec::with_capacity(4800 * 2);
    for i in 0..4800 {
        let v = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin() * 20_000.0;
        smpl.extend_from_slice(&(v.round() as i16).to_le_bytes());
    }
    let info = list(b"INFO", &chunk(b"INAM", b"Test Grand Piano\0"));
    let sdta = list(b"sdta", &chunk(b"smpl", &smpl));

    // 1 preset + terminal EOP.
    let mut phdr = Vec::new();
    phdr.extend_from_slice(&fixed_str("Grand Piano", 20));
    phdr.extend_from_slice(&0u16.to_le_bytes()); // preset 0
    phdr.extend_from_slice(&0u16.to_le_bytes()); // bank 0
    phdr.extend_from_slice(&0u16.to_le_bytes()); // pbag 0
    phdr.extend_from_slice(&[0u8; 12]);
    phdr.extend_from_slice(&fixed_str("EOP", 20));
    phdr.extend_from_slice(&0u16.to_le_bytes());
    phdr.extend_from_slice(&0u16.to_le_bytes());
    phdr.extend_from_slice(&(pbag_gens.len() as u16 - 1).to_le_bytes());
    phdr.extend_from_slice(&[0u8; 12]);

    let mut pbag = Vec::new();
    for &g in pbag_gens {
        pbag.extend_from_slice(&g.to_le_bytes());
        pbag.extend_from_slice(&0u16.to_le_bytes());
    }

    let mut pgen = Vec::new();
    for &inst_id in pgen_insts {
        pgen.extend_from_slice(&GEN_INSTRUMENT.to_le_bytes());
        pgen.extend_from_slice(&inst_id.to_le_bytes());
    }
    pgen.extend_from_slice(&0u16.to_le_bytes());
    pgen.extend_from_slice(&0u16.to_le_bytes());

    // 1 instrument + EOI.
    let mut inst = Vec::new();
    inst.extend_from_slice(&fixed_str("PianoInst", 20));
    inst.extend_from_slice(&0u16.to_le_bytes());
    inst.extend_from_slice(&fixed_str("EOI", 20));
    inst.extend_from_slice(&(ibag_gens.len() as u16 - 1).to_le_bytes());

    let mut ibag = Vec::new();
    for &g in ibag_gens {
        ibag.extend_from_slice(&g.to_le_bytes());
        ibag.extend_from_slice(&0u16.to_le_bytes());
    }

    let mut igen = Vec::new();
    for &(oper, amount) in igens {
        igen.extend_from_slice(&oper.to_le_bytes());
        igen.extend_from_slice(&amount.to_le_bytes());
    }
    igen.extend_from_slice(&0u16.to_le_bytes());
    igen.extend_from_slice(&0u16.to_le_bytes());

    // 1 sample header + EOS.
    let mut shdr = Vec::new();
    shdr.extend_from_slice(&fixed_str("SineA4", 20));
    shdr.extend_from_slice(&0u32.to_le_bytes()); // start
    shdr.extend_from_slice(&4800u32.to_le_bytes()); // end
    shdr.extend_from_slice(&0u32.to_le_bytes()); // loop start
    shdr.extend_from_slice(&4800u32.to_le_bytes()); // loop end
    shdr.extend_from_slice(&48_000u32.to_le_bytes()); // rate
    shdr.push(69); // A4
    shdr.push(0); // pitch correction
    shdr.extend_from_slice(&0u16.to_le_bytes());
    shdr.extend_from_slice(&1u16.to_le_bytes()); // monoSample
    shdr.extend_from_slice(&fixed_str("EOS", 20));
    shdr.extend_from_slice(&[0u8; 26]);

    let mut pdta_body = Vec::new();
    pdta_body.extend_from_slice(&chunk(b"phdr", &phdr));
    pdta_body.extend_from_slice(&chunk(b"pbag", &pbag));
    pdta_body.extend_from_slice(&chunk(b"pgen", &pgen));
    pdta_body.extend_from_slice(&chunk(b"inst", &inst));
    pdta_body.extend_from_slice(&chunk(b"ibag", &ibag));
    pdta_body.extend_from_slice(&chunk(b"igen", &igen));
    pdta_body.extend_from_slice(&chunk(b"shdr", &shdr));
    let pdta = list(b"pdta", &pdta_body);

    let mut sfbk = Vec::new();
    sfbk.extend_from_slice(b"sfbk");
    sfbk.extend_from_slice(&info);
    sfbk.extend_from_slice(&sdta);
    sfbk.extend_from_slice(&pdta);
    chunk(b"RIFF", &sfbk)
}

#[test]
fn parses_sf2_bank_and_renders_polyphonic_chord() {
    let bytes = build_minimal_sf2();
    let sf2 = Sf2Instrument::from_bytes(&bytes, "Fallback").unwrap();
    assert_eq!(sf2.name, "Test Grand Piano");
    assert_eq!(sf2.presets.len(), 1);
    assert_eq!(sf2.presets[0].name, "Grand Piano");
    let summary = sf2.summary();
    assert_eq!(summary.format, "sf2");
    assert_eq!(summary.key_low, Some(36));
    assert_eq!(summary.key_high, Some(84));
    assert_eq!(summary.presets, vec!["000:000 Grand Piano"]);

    let audio = sf2
        .render_notes(
            0,
            &[
                SamplerNote { start_ms: 0.0, duration_ms: 80.0, pitch: 60, velocity: 110 },
                SamplerNote { start_ms: 0.0, duration_ms: 80.0, pitch: 64, velocity: 100 },
                SamplerNote { start_ms: 0.0, duration_ms: 80.0, pitch: 67, velocity: 95 },
            ],
            48_000,
        )
        .unwrap();
    assert_eq!(audio.channels, 2);
    assert_eq!(audio.sample_rate, 48_000);
    assert!(!audio.samples.is_empty());
    let peak = audio.samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
    assert!(peak > 0.1 && peak <= 1.0, "unexpected peak {peak}");
    assert!(audio.samples.iter().all(|s| s.is_finite()));
}

const KEYS_36_84: (u16, u16) = (GEN_KEY_RANGE, u16::from_le_bytes([36, 84]));
const KEYS_85_96: (u16, u16) = (GEN_KEY_RANGE, u16::from_le_bytes([85, 96]));
const SAMPLE_0: (u16, u16) = (GEN_SAMPLE_ID, 0);

#[test]
fn reversed_or_out_of_range_bags_fail_cleanly_instead_of_panicking() {
    let igens = [KEYS_36_84, SAMPLE_0];
    // Instrument bag starts after it ends (2 > 0), or past the generator list.
    for ibag_gens in [[2u16, 0], [99, 1]] {
        let err = Sf2Instrument::from_bytes(&build_sf2(&[0, 1], &[0], &ibag_gens, &igens), "x").unwrap_err();
        assert!(err.contains("no playable presets"), "ibag {ibag_gens:?}: {err}");
    }
    // Preset bag starts after it ends (1 > 0), or past the generator list.
    for pbag_gens in [[1u16, 0], [99, 0]] {
        let err = Sf2Instrument::from_bytes(&build_sf2(&pbag_gens, &[0], &[0, 2], &igens), "x").unwrap_err();
        assert!(err.contains("no playable presets"), "pbag {pbag_gens:?}: {err}");
    }
}

#[test]
fn reversed_instrument_bag_is_skipped_and_valid_zone_survives() {
    // Bag 0 is reversed (4 > 2) and must not become a global zone; bag 1 covers generators 2..4.
    let igens = [KEYS_36_84, SAMPLE_0, KEYS_85_96, SAMPLE_0];
    let sf2 = Sf2Instrument::from_bytes(&build_sf2(&[0, 1], &[0], &[4, 2, 4], &igens), "x").unwrap();
    assert_eq!(sf2.presets.len(), 1);
    assert_eq!(sf2.presets[0].zones.len(), 1);
    assert_eq!((sf2.presets[0].zones[0].lokey, sf2.presets[0].zones[0].hikey), (85, 96));
}

#[test]
fn reversed_preset_bag_is_skipped_and_valid_zone_survives() {
    // Bag 0 is reversed (2 > 1); bag 1 covers generator 1 (instrument 0).
    let sf2 = Sf2Instrument::from_bytes(&build_sf2(&[2, 1, 2], &[0, 0], &[0, 2], &[KEYS_36_84, SAMPLE_0]), "x").unwrap();
    assert_eq!(sf2.presets.len(), 1);
    assert_eq!(sf2.presets[0].zones.len(), 1);
    assert_eq!((sf2.presets[0].zones[0].lokey, sf2.presets[0].zones[0].hikey), (36, 84));
}
