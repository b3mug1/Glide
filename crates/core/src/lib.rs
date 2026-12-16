//! Платформо-независимое ядро Glide: модели, фильтры, реестр окон и state machine.

mod activation;
pub mod alt_tab;
pub mod anim;
pub mod filter;
pub mod icons;
pub mod input;
pub mod model;
pub mod preview;
pub mod registry;
pub mod switcher;
pub mod theme;

pub use activation::{ActivationError, ActivationOutcome};
pub use anim::{ease_out, progress, AnimTimings};
pub use filter::{is_switchable, FilterConfig, RawWindow};
pub use icons::{alpha_from_mask_if_missing, bgra_to_rgba, IconImage, LruCache};
pub use input::{Hotkey, InputEvent};
pub use model::{IconKey, MonitorId, WindowEntry, WindowId};
pub use preview::{fit_rect, PreviewState, PxRect};
pub use registry::{WindowRegistry, WindowSource};
pub use switcher::{Outcome, State, Switcher};
pub use theme::{contrast_ratio, Rgba, ThemeMode, ThemeTokens};
