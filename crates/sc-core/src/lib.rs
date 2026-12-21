//! Star Citizen keybindings, independent of any deck platform.
//!
//! Depends on `deck-input` for simulating input and on sc-holotable for
//! installations, `Data.p4k` and `global.ini` — never on a platform crate, so
//! a Stream Deck plugin could use it as well.

pub mod executor;
pub mod face;
pub mod generate;
pub mod input;
pub mod labels;
pub mod load;
pub mod model;
pub mod overlay;
pub mod parser;
pub mod toggles;
pub mod user_cfg;

pub use load::{LoadedBindings, load, load_defaults};
pub use sc_discovery::{self, Channel, Installation};
pub use sc_extract::LocaleMap;

/// Action maps hidden from pickers: not implemented in-game, debug-only, or
/// not useful to players.
pub const HIDDEN_ACTION_MAPS: &[&str] = &[
    "spaceship_auto_weapons",      // AI auto-targeting controls
    "hacking",                     // not implemented in-game
    "debug",                       // developer-only
    "IFCS_controls",               // cryptic A/B/X/Y options
    "flycam",                      // internal camera tool
    "character_customizer",        // character creator
    "RemoteRigidEntityController", // internal entity controller
    "server_renderer",             // server-side renderer controls
];
