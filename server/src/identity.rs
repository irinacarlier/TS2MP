pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ACCEPTED_MOD_VERSION: &str = "0.1.0";
// SHA-256 of the published TSAutomation.dll of ACCEPTED_MOD_VERSION. Until the release DLL exists
// this is a placeholder no real file hashes to: only `dev_mode = true` in server.cfg, which skips
// this check, admits a DLL of ACCEPTED_MOD_VERSION (the tests send the placeholder itself).
pub const ACCEPTED_MOD_SHA256: &str = RELEASE_DLL_SHA256_PLACEHOLDER;
const RELEASE_DLL_SHA256_PLACEHOLDER: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";
