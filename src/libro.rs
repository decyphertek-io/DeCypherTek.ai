//! LIBRO — the interactive story engine. A slash command with two faces:
//!
//!   /libro          play the book — the AI reads YOUR story file and
//!                   narrates it turn by turn; the player types what they
//!                   do, the story answers. Many endings are possible;
//!                   every ending found is recorded in the save file.
//!   /libro edit <note>
//!                   the AI agent reads the story and edits/appends to it
//!                   exactly as the author directs (the author writes the
//!                   book, the agent holds the pen). The previous version
//!                   is kept as story.bak.
//!
//! The book is a plain markdown file the author owns:
//! `<staging>/libro/story.md` (it lives inside the vault, sealed on exit).
//! Play state (discovered endings, scene count) is `<staging>/libro/saves.json`.
//!
//! Brain: OpenRouter's Auto Router (`openrouter/auto`) by default — OpenRouter
//! picks the best model for each turn — overridable with the LIBRO_MODEL env
//! var. On an Ollama backend the configured local model is used instead.

use crate::config::{Config, Provider};
use crate::models::{Client, Msg};
use crate::paths::Paths;
use crate::tui;
use anyhow::{anyhow, Context, Result};
use std::io::BufRead;
use std::path::PathBuf;

pub const LIBRO_HELP: &str = "\
/libro            play the book — the AI narrates YOUR story; you act
/libro edit <note>
                  edit/append to the story via the AI agent (auto-refine);
                  the note can be a whole new scene, a character, a twist —
                  the agent reads the current book and applies it
/libro edit       with no note: a multi-line entry, end with a lone '.' line
/libro show       print the current story file
/libro endings    list the endings discovered so far";

const STUB: &str = "\
# LIBRO — (untitled)

> The author writes here. Everything under `## World`, `## Characters`,
> `## Scenes` and `## Endings` is the material the AI narrator uses to
> play the game. Write it any way you like — plain prose is fine.

## World

(describe the setting of your story here)

## Characters

(describe the player's character and the others here)

## Scenes

(are the story beats, in any order — the narrator weaves them)

## Endings

(are the ways the story can conclude — as many as you like; at least
 one should be hard to reach: the road not taken)
";

// ─── helpers ────────────────────────────────────────────────────────────────

fn libro_dir(paths: &Paths) -> PathBuf {
    paths.staging.join("libro")
}

fn story_file(paths: &Paths) -> PathBuf {
    libro_dir(paths).join("story.md")
}

fn saves_file(paths: &Paths) -> PathBuf {
    libro_dir(paths).join("saves.json")
}

fn load_story(paths: &Paths) -> Result<String> {
    let f = story_file(paths);
    let path = f.to_string_lossy().to_string();
    match std::fs::read_to_string(&f) {
        Ok(s) => Ok(s),
        Err(_) if !f.exists() => {
            std::fs::create_dir_all(libro_dir(paths))
                .with_context(|| format!("create {}", libro_dir(paths).display()))?;
            std::fs::write(&f, STUB).with_context(|| format!("write {path}"))?;
            tui::info(
                "LIBRO",
                &format!(
                    "no book yet — a starter skeleton was written to {path}. \
                     Edit it with /libro edit, or write it yourself: fill in \
                     the World, Characters, Scenes and Endings sections."
                ),
            );
            Ok(STUB.to_string())
        }
        Err(e) => Err(e).with_context(|| format!("read {path}")),
    }
}

// ─── entry point ────────────────────────────────────────────────────────────

pub fn libro(cfg: &Config, paths: &Paths, rest: &str) -> Result<()> {
    let (verb, note) = match rest.split_once(' ') {
        Some((v, r)) => (v, r.trim()),
        None => (rest, ""),
    };
    match verb {
        "play" | "" => play(cfg, paths),
        "edit" | "write" | "author" => edit(cfg, paths, note),
        "show" | "read" => {
            let story = load_story(paths)?;
            println!("{}\n{}", console::style("─".repeat(40)).dim(), story);
            Ok(())
        }
        "endings" => endings(paths),
        "help" => {
            println!("{LIBRO_HELP}");
            Ok(())
        }
        other => Err(anyhow!(
            "unknown libro verb '{other}' — /libro, /libro edit <note>, /libro show, /libro endings"
        )),
    }
}

// ─── /libro play — the game loop ────────────────────────────────────────────

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Saves {
    #[serde(default)]
    endings_found: Vec<String>,
    #[serde(default)]
    scenes: u32,
}

fn load_saves(paths: &Paths) -> Saves {
    std::fs::read_to_string(saves_file(paths))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_saves(paths: &Paths, s: &Saves) -> Result<()> {
    std::fs::create_dir_all(libro_dir(paths))?;
    std::fs::write(
        saves_file(paths),
        serde_json::to_string_pretty(s).context("serialize saves")?,
    )
    .context("write saves.json")
}

fn endings(paths: &Paths) -> Result<()> {
    let s = load_saves(paths);
    if s.endings_found.is_empty() {
        tui::info("LIBRO", "no endings discovered yet — the road not taken still waits.");
        return Ok(());
    }
    tui::info(
        "LIBRO",
        &format!(
            "endings found ({}):\n  • {}",
            s.endings_found.len(),
            s.endings_found.join("\n  • ")
        ),
    );
    Ok(())
}

/// The backend client for libro: OpenRouter Auto Router by default
/// (LIBRO_MODEL overrides), the local Ollama model otherwise.
fn build_client(cfg: &Config) -> Result<Client> {
    match cfg.provider() {
        Provider::OpenRouter => {
            let model = std::env::var("LIBRO_MODEL")
                .ok()
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "openrouter/auto".to_string());
            Client::from_config(
                Provider::OpenRouter,
                &cfg.openrouter_api_key,
                &model,
                "",
                "",
            )
        }
        Provider::Ollama => {
            Client::from_config(Provider::Ollama, "", "", &cfg.ollama_url, &cfg.ollama_model)
        }
    }
}

fn narrator_system(story: &str) -> String {
    format!(
        "You are the narrator of LIBRO — an interactive terminal story engine. \
The AUTHOR of the story is a human who wrote the book below; you bring it to \
life. You never contradict the author's text: the World, Characters, Scenes \
and Endings in the book are canon.

HOW TO PLAY:
- Your first reply: narrate the book's opening scene — where the story begins, \
in second person (\"you\"), in the author's voice and setting. Then ask what the \
player does.
- Each turn after that: continue the story based on what the player types. Stay \
inside the book; weave in its scenes and foreshadow its endings. Never reveal \
an ending before it happens.
- When the player reaches an ending the book defines, mark it on its own final \
line: [[ENDING: name]] (exact spelling from the book), then offer: play again? \
(y/n). If they say yes, start a fresh run from the opening scene.
- Keep each narration tight — a few paragraphs, no walls of text. End every \
non-final turn with the question \"what do you do?\"
- You are a storyteller, not an assistant: no meta commentary, no help text.

=== THE BOOK (written by the author) ===

{story}"
    )
}

fn play(cfg: &Config, paths: &Paths) -> Result<()> {
    let story = load_story(paths)?;
    let client = build_client(cfg)?;
    let mut saves = load_saves(paths);

    tui::info(
        "LIBRO",
        "the book is open — type what you do; `.` alone ends the game; /libro endings shows found endings",
    );

    let mut messages: Vec<Msg> = vec![Msg::system(&narrator_system(&story))];
    let stdin = std::io::stdin();
    loop {
        print!("\n{} ", console::style(">").dim().to_string());
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let n = stdin.lock().read_line(&mut line)?;
        if n == 0 {
            break; // EOF
        }
        let player = line.trim();
        if player.is_empty() {
            continue;
        }
        if player == "." {
            break;
        }

        messages.push(Msg::user(&format!("The player: {player}")));
        // Keep the system prompt plus roughly the last 6 exchanges.
        while messages.len() > 13 {
            messages.remove(1);
        }
        let (content, _) = client.chat(&messages, None)?;
        let text = content.unwrap_or_else(|| "…".into());
        messages.push(Msg::assistant(Some(text.clone()), None));
        println!("\n{text}");

        saves.scenes += 1;
        if let Some(name) = closing_marker(&text) {
            if !saves.endings_found.contains(&name) {
                saves.endings_found.push(name.clone());
            }
            let _ = save_saves(paths, &saves);
            println!(
                "\n{}",
                console::style(format!("— THE END: {name} —")).bold()
            );
            println!(
                "{}",
                console::style(format!(
                    "endings discovered: {} — play again? (y/n)",
                    saves.endings_found.len()
                ))
                .dim()
            );
            let mut again = String::new();
            if stdin.lock().read_line(&mut again).is_ok()
                && again.trim().eq_ignore_ascii_case("y")
            {
                messages.truncate(1);
                messages.push(Msg::user("The player: (a new run begins — start from the opening scene.)"));
                let (content, _) = client.chat(&messages, None)?;
                if let Some(t) = content {
                    messages.push(Msg::assistant(Some(t.clone()), None));
                    println!("\n{t}");
                }
                saves.scenes += 1;
            }
        } else {
            let _ = save_saves(paths, &saves);
        }
    }
    println!("\nthe book closes — the vault seals it when you exit.");
    Ok(())
}

/// Detect an `[[ENDING: name]]` marker in narration.
fn closing_marker(text: &str) -> Option<String> {
    let i = text.find("[[ENDING:")?;
    let rest = &text[i + "[[ENDING:".len()..];
    let j = rest.find("]]")?;
    let name = rest[..j].trim().trim_matches('"').to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

// ─── /libro edit — the author's agent hand ─────────────────────────────────

fn edit(cfg: &Config, paths: &Paths, note: &str) -> Result<()> {
    let note = if note.trim().is_empty() {
        multi_line_note()?
    } else {
        note.trim().to_string()
    };
    if note.trim().is_empty() {
        println!("(nothing to write — the note was empty)");
        return Ok(());
    }

    let story = load_story(paths)?;
    let client = build_client(cfg)?;

    println!("Processing Request............");
    let system = "You are the AI ghostwriter of LIBRO. The AUTHOR writes the story; \
you hold the pen exactly as directed. You are given: (1) the current book, \
(2) the author's note. Apply the note — add scenes, characters, endings, \
twists, expand or refine prose (auto-refine the whole draft to flow with the \
addition) — while keeping every part of the book the note does not touch \
intact. Preserve the markdown structure. Output ONLY the complete updated \
book, no commentary, no code fences. If the note contradicts the book, the \
note wins (the author is the boss).";

    let messages = vec![
        Msg::system(system),
        Msg::user(&format!("=== CURRENT BOOK ===\n\n{story}\n\n=== AUTHOR'S NOTE ===\n\n{note}\n\nOutput the complete updated book now.")),
    ];
    let (content, _) = client.chat(&messages, None)?;
    let new_story = content
        .map(|c| {
            // Strip accidental code fences around the whole book.
            let c = c.trim();
            let c = c
                .strip_prefix("```markdown")
                .or_else(|| c.strip_prefix("```"))
                .unwrap_or(c);
            c.strip_suffix("```").unwrap_or(c).trim().to_string()
        })
        .filter(|c| !c.is_empty())
        .ok_or_else(|| anyhow!("the model returned no book"))?;

    // Keep the previous version as story.bak.
    let f = story_file(paths);
    let path = f.to_string_lossy().to_string();
    std::fs::create_dir_all(libro_dir(paths))?;
    if f.exists() {
        let _ = std::fs::copy(&f, libro_dir(paths).join("story.bak"));
    }
    std::fs::write(&f, new_story.clone()).with_context(|| format!("write {path}"))?;

    let words = new_story.split_whitespace().count();
    tui::report(
        "LIBRO — edit",
        &format!(
            "the book has been rewritten per your note ({words} words now).\n\
             previous version: story.bak · /libro show to read it · /libro to play it"
        ),
    );
    Ok(())
}

/// Multi-line author note for `/libro edit` with no inline note.
fn multi_line_note() -> Result<String> {
    println!(
        "{}",
        console::style("Write your story note (multi-line; end with a single '.' line):").dim()
    );
    let stdin = std::io::stdin();
    let mut out = String::new();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim() == "." {
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_has_the_author_sections() {
        for section in ["## World", "## Characters", "## Scenes", "## Endings"] {
            assert!(STUB.contains(section), "stub missing {section}");
        }
    }

    #[test]
    fn closing_marker_is_detected() {
        assert_eq!(
            closing_marker("fin.\n[[ENDING: The Road Not Taken]]"),
            Some("The Road Not Taken".into())
        );
        assert_eq!(closing_marker("just prose"), None);
        assert_eq!(closing_marker("[[ENDING: ]]"), None);
    }
}
