//! The open song of the standalone timing tool. All interactive times are sound milliseconds.
mod click_sound;
mod draft;
mod map_copy;
mod player;
mod session;
mod source;

pub use click_sound::{ClickKit, ClickSetup, ClickSlot};
pub use dawsu_media_pool::wave::WaveLevels;
pub use dawsu_timing::{
    Analysis, Attack, AttackBand, AttackColor, Line, Margin,
    meter::{ClickCue, CountBar, MeterChange, MeterExport, MeterPlan, MeterTrack, Signature, export_file_lines, export_lines},
    retime::{Comparison, FitStats, Focus, Method, OptionFit},
    sheet::{Beat, Check, Count, Edit, Mark, SNAP_DIVISORS, Scope, Sheet, SnapGrid, SnapTick, nearest_attack},
};
pub use map_copy::{CopyImpact, preview_copy};
pub use player::{Filter, Player};
pub use session::{Document, DrumStatus, Session};
pub use source::{Source, timing_text};

/// Map time is sound time minus this shift, unless overridden by the user.
/// After separate MP3 decoder lead correction, 23 ms gave the best mean beat match within 5 ms across 160 steady songs.
pub const DEFAULT_SHIFT_MS: f64 = 23.0;
