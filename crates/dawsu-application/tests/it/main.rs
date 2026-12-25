//! The integration tests of dawsu-application, in one program: each test program links the whole
//! application again. Only `data_folder_override.rs` stays apart, because it changes its process.

mod commands;
mod copy_mixes;
mod corpus_soak;
mod document;
mod drum_corpus_eval;
mod drum_rows_when_off;
mod export_osz;
mod export_osz_unsaved;
mod export_soak;
mod generate_mix;
mod mv_cases;
mod output;
mod recovery;
mod stale_job_status;
mod wave_drum_bands;
