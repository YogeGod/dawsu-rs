//! The picture of one mapset: its background and title, the song's waveform and every difficulty
//! as a row of diamonds. The song list shows it small, the Mapset Overview large, and a zoom from
//! one to the other is the same picture laid out for a size in between.
//!
//! No `Application` here: `layout` says where everything sits and the other modules draw what they
//! are given. Buttons, clicks and keys belong to the screens that show the picture.

pub(crate) mod background;
pub(crate) mod clock;
pub(crate) mod first_click;
pub(crate) mod hue;
pub(crate) mod layout;
pub(crate) mod paint;
pub(crate) mod row;
pub(crate) mod scene;
pub(crate) mod time_ruler;
