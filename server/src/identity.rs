pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ACCEPTED_MOD_VERSION: &str = "0.1.0";
// SHA-256 of the published TSAutomation.dll of ACCEPTED_MOD_VERSION. Until the release DLL exists
// this is a placeholder no real file hashes to: the server program only starts with
// `dev_mode = true` in server.cfg, which skips the check (the tests send the placeholder itself).
pub const ACCEPTED_MOD_SHA256: &str = PLACEHOLDER_SHA256;
pub const PLACEHOLDER_SHA256: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";
