// U ui/dialogs/torrent_properties/widgets/mod.rs, dodaj:

pub mod structs;
pub mod information;
pub mod peers;
pub mod trackers;
pub mod files;
pub mod limits;
pub mod health;

// Re-export glavnih struktura i funkcija
pub use structs::*;
pub use information::*;
pub use peers::*;
pub use trackers::*;
pub use files::*;
pub use limits::*;
pub use health::*;
