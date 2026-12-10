//! DeCypherTek.ai — one Rust binary, Linux only: the Podroid Android VM first,
//! every other aarch64/x86_64 Linux from the same release pipeline.
//!
//! Lifecycle: launch → password → vault unseals into staging/ → the slash shell
//! runs → exit seals everything back into the encrypted vault.

mod agent;
mod chatlog;
mod config;
mod extract;
mod libro;
mod mcp;
mod models;
mod paths;
mod research;
mod setup;
mod shell;
mod tools;
mod tui;
mod util;
mod vault;
mod vector;
mod wiki;

use anyhow::{Context, Result};
use paths::Paths;
use std::io::IsTerminal;

const HELP: &str = "\
DeCypherTek.ai — a customizable, self-learning AI agent in one Rust binary.

USAGE:
  decyphertek.ai         launch the slash shell (asks vault password, decrypts memory)
  decyphertek.ai setup   the setup wizard — fresh installs stay simple (brain +
                         leash, defaults for the rest); on an existing agent it
                         is the full customizer, same as /setup inside the shell
  decyphertek.ai --help  this help
  decyphertek.ai --version  print version

Everything lives encrypted in ~/.decyphertek.ai/vault.dct; it is decrypted
for the session on launch and sealed again on exit. Inside the shell, type
@help for agent commands — anything else runs in your shell as typed.";

fn main() {
    if let Err(e) = try_main() {
        tui::error(&format!("{e:#}"));
        std::process::exit(1);
    }
}

fn try_main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help") | Some("-h") | Some("help") => {
            println!("{HELP}");
            Ok(())
        }
        Some("--version") | Some("-V") => {
            println!("decyphertek.ai {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("setup") | Some("wizard") => cmd_setup(),
        _ => cmd_run(),
    }
}

/// `decyphertek.ai setup`: the wizard — quick on a fresh install (brain +
/// leash, then defaults), full customization when a config exists.
fn cmd_setup() -> Result<()> {
    let paths = Paths::from_home().context("locate home directory")?;
    std::fs::create_dir_all(&paths.root)
        .with_context(|| format!("create {}", paths.root.display()))?;

    // Existing agent: unlock it first, then re-run the wizard over it.
    let mut key: Option<[u8; 32]> = None;
    let mut salt: Option<[u8; 16]> = None;
    if paths.vault_file.exists() {
        let (k, s) = unlock(&paths)?;
        key = Some(k);
        salt = Some(s);
        vault::unseal(&paths, &k)?;
    }

    if !std::io::stdin().is_terminal() {
        return Err(anyhow::anyhow!(
            "the setup wizard is interactive — run it in a real terminal"
        ));
    }

    let existing = if paths.config_file.exists() {
        Some(config::Config::load(&paths)?)
    } else {
        None
    };
    setup::wizard(&paths, existing.as_ref())?;

    // Fresh install: nothing sealed yet — pick a password and seal now.
    if key.is_none() {
        let password = setup::prompt_new_password()?;
        let s = new_salt()?;
        let k = vault::derive_key(&password, &s)?;
        std::fs::create_dir_all(&paths.root)
            .with_context(|| format!("create {}", paths.root.display()))?;
        vault::seal(&paths, &k, &s)?;
        tui::info(
            "VAULT",
            "Sealed and encrypted ~/.decyphertek.ai/vault.dct. Launch with: decyphertek.ai",
        );
        return Ok(());
    }

    // Existing install: re-seal with the key we already hold.
    let k = key.unwrap();
    let s = salt.unwrap();
    vault::seal(&paths, &k, &s)?;
    tui::info("VAULT", "Vault re-sealed. Launch with: decyphertek.ai");
    Ok(())
}

/// `decyphertek.ai` — the normal flow: detect setup state, run the walkthrough
/// automatically on a fresh install, and land in the slash shell either way.
fn cmd_run() -> Result<()> {
    let paths = Paths::from_home().context("locate home directory")?;
    std::fs::create_dir_all(&paths.root)
        .with_context(|| format!("create {}", paths.root.display()))?;

    // No agent at all → first-run wizard, then straight into the shell.
    if !paths.vault_file.exists() {
        let stale = paths.staging.exists() && paths.config_file.exists();
        if stale {
            tui::warn(
                "RECOVERY",
                "Found unsealed leftovers from a crashed first session — starting \
                 the walkthrough again (nothing sealed existed yet).",
            );
        }
        if !std::io::stdin().is_terminal() {
            return Err(anyhow::anyhow!(
                "no agent found — run `decyphertek.ai setup` in a real terminal first"
            ));
        }
        let _ = std::fs::remove_dir_all(&paths.staging);
        setup::wizard(&paths, None)?;
        let password = setup::prompt_new_password()?;
        let salt = new_salt()?;
        let key = vault::derive_key(&password, &salt)?;
        vault::seal(&paths, &key, &salt)?;
        shell_session(&paths, key, salt)
    } else {
        // Normal launch: password → unseal → shell → seal.
        let (key, salt) = unlock(&paths)?;
        shell_session(&paths, key, salt)
    }
}

/// Unseal → shell → seal. Shared by fresh setups (auto-continue) and
/// normal launches — one path, one lifecycle.
fn shell_session(paths: &Paths, key: [u8; 32], salt: [u8; 16]) -> Result<()> {
    vault::unseal(paths, &key)?;

    let mut cfg = config::Config::load(paths).context("load config from vault")?;
    let mut vectors = vector::Vectors::open(&paths.vector_db)?;

    // Memory differential: the wiki (including hand-edited pages) is
    // re-indexed into vector memory here, so every run starts with a
    // current, searchable memory — fast vector recall instead of
    // list-then-read everything. Cheap when nothing changed.
    let wiki_changed = wiki::refresh_index_page(paths, &vectors)
        .and_then(|_| wiki::sync_index(paths, &vectors))
        .map(|(_, changed)| changed)
        .unwrap_or(0);
    if wiki_changed > 0 {
        println!(
            "{}",
            console::style(format!(
                "wiki memory re-indexed: {wiki_changed} page(s) changed"
            ))
            .dim()
        );
    }

    let rotated = chatlog::rotate_old_logs(paths)?;
    if rotated.0 > 0 {
        println!(
            "{}",
            console::style(format!(
                "{} old chat logs rotated into {}",
                rotated.0, rotated.1
            ))
            .dim()
        );
    }

    let mut key = key;
    shell::run(&mut cfg, paths, &mut vectors, &mut key, salt)?;

    // Seal the vault back up — quiet, like logging out of any terminal.
    vault::seal(paths, &key, &salt)?;
    println!("{}", console::style("Vault sealed.").dim());
    Ok(())
}

fn new_salt() -> Result<[u8; 16]> {
    let mut s = [0u8; 16];
    getrandom::getrandom(&mut s).map_err(|e| anyhow::anyhow!("generate salt: {e}"))?;
    Ok(s)
}

/// Ask for the vault password up to 3 times and verify it against the seal.
fn unlock(paths: &Paths) -> Result<([u8; 32], [u8; 16])> {
    if !std::io::stdin().is_terminal() {
        return Err(anyhow::anyhow!(
            "vault unlock needs an interactive terminal"
        ));
    }
    let salt = vault::vault_salt(paths)?;
    let mut tries = 0;
    loop {
        tries += 1;
        let password = setup::prompt_unlock()?;
        let k = vault::derive_key(&password, &salt)?;
        match vault::verify_password(paths, &k) {
            Ok(()) => return Ok((k, salt)),
            Err(_) if tries < 3 => {
                tui::warn("VAULT", "Wrong password — try again.");
            }
            Err(e) => return Err(e),
        }
    }
}
