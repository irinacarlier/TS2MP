pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ACCEPTED_MOD_VERSION: &str = "0.1.0";
// SHA-256 of the published TSAutomation.dll of ACCEPTED_MOD_VERSION. With PLACEHOLDER_SHA256 here,
// the server program only starts with `dev_mode = true` in server.cfg.
pub const ACCEPTED_MOD_SHA256: &str =
    "1e643f734a0070e60d18a3f644d1ac6dd729a7ebe7b2af9c370aebbe08fa2b20";
pub const PLACEHOLDER_SHA256: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";
