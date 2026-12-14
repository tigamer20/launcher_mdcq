//! Stub: the real account.rs (Microsoft account storage) comes from the auth port (branch rs/auth), which replaces
//! this file. Only what migrate.rs calls is here.

/// --import-account: reads the account bridge.js sends on stdin and saves it. Returns the exit code.
pub fn import_from_stdin() -> i32 {
    eprintln!("--import-account: pas encore disponible dans cette version.");
    1
}
