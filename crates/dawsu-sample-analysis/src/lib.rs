//! Pure sample analysis engines with no session state: the acoustic and filename drum
//! classifier, sample fingerprints with their `.dawsufp` cache and similarity ranking, and the
//! FFT spectrum and pitch analyser. `dawsu-application` owns job wiring, caches tied to
//! `Application` state and `view_revision`. Nothing here places hits (osu! RC).

pub mod attack_match;
pub mod drum_classify;
mod fft32;
pub mod sample_fingerprint;
pub mod spectrum;
