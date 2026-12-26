//! Everything that is specific to this game.
pub const TITLE: &str = "Batman: Arkham City GOTY";
/// Folder with the cooked packages, relative to the game folder.
pub const COOKED: &str = "BmGame/CookedPCConsole";
/// A file that identifies the game folder.
pub const MARKER: &str = "BmGame/CookedPCConsole/BmGame.upk";
/// FNV-1a hash of the round Xbox d-pad that is drawn directly in the gadget selector.
pub const ROUND_DPAD: u64 = 0x0581_9445_af41_2830;
