# Feature Proposal: Skill Store & Skeleton Subagents

## Summary

Adminotaur already builds subagents on the fly — specialized prompt + tool
configurations spawned per task. This feature makes those subagents
**installable, reusable, and shareable**: a central "skill store" repo that
users pull individual role templates from (e.g. a Cybersecurity Analyst),
each one pairing a wiki page of instructions with references to the MCP
servers the role needs.

**One sentence:** turn Adminotaur's ad-hoc subagent construction into a
drop-in template system — Adminotaur keeps responsibility for MCP
registration, authentication, and the leash; the store only ships
declarative capability descriptions.

## Problem

- Subagents are built free-form at runtime: knowledge does not survive,
  is not versioned, and cannot be shared between installs.
- Publishers of new roles (security, ops, docs) have no delivery channel
  short of forking the whole application.
- Every user who wants the same role repeats the same setup work.

## Design

### The store (a normal GitHub repo — no releases, no clone)

```
decyphertek-skills/
  skills/
    cybersec-analyst.yml     # manifest: capabilities (declarative)
    cybersec-analyst.md      # wiki page: instructions (memory)
    netops-analyst.yml       # ... one pair per skill
  catalog.json               # optional index: names, descriptions, hashes
```

### The manifest (capabilities, never commands)

```yaml
name: cybersec-analyst
prompt: |
  You are a security analyst subagent. ...
tools: [read_files, run_command, web_search]
read_paths: [scans/, logs/]
write_paths: []
mcp: [nmap, virustotal]     # references only — Adminotaur registers + auths
wiki: [nmap-cheatsheet]
```

### Install flow (per skill, not per repo)

1. `/packs` (or a step in the setup wizard) lists the store's `skills/`
   directory via the GitHub API; fuzzy-select a skill — the same UX as
   the existing `/mcp` store flow.
2. Fetch exactly two files over raw GitHub: the manifest and the wiki
   page. Record the source commit SHA in `installed.json` — this is the
   lightweight substitute for releases.
3. The wiki page drops into the wiki directory and is auto-chunked into
   RAG memory (already automatic for every wiki page).
4. Any referenced MCP server not yet registered routes into the existing
   `/mcp` machinery: Docker pull, API-key prompt sealed into the vault,
   hardened-container launch, verification.
5. The manifest's requested tools/paths are **clamped to the local
   leash**: a skill may only use grants the host already allows, or
   prompt the user to grant more at install time. It can never silently
   widen or bypass the leash.

### Division of responsibility

| Concern | Owner |
|---|---|
| Skill manifests + wiki instructions | The store repo |
| MCP server registration, image pulls, credential vaulting | Adminotaur / `/mcp` (local instance) |
| The leash (what is actually permitted) | Local instance, always |
| Per-task instructions at spawn time | Adminotaur — the skeleton is static; Adminotaur supplies the task template |

### The subagent at runtime

The "skeleton subagent" is a static lookup, not a runtime construction:
`cybersec-analyst` resolves to its manifest-derived prompt, toolset, and
MCP visibility. Adminotaur hands down only the task-specific fill: the
goal, run-specific paths, any extra inline instructions. This composes
with the existing self-building-subagent behavior — packs replace the
boilerplate, Adminotaur still customizes per task.

## Guarantees & safety properties

- **Honest-agent invariant preserved**: the `.md` instructions go into
  memory/wiki only; the enforced leash text is computed from the
  declarative manifest by our code. Third-party skill prose can never
  become prompt-injected privilege escalation.
- **Least privilege**: nothing a skill requests exceeds the local leash;
  expansion requires explicit user consent at install time.
- **No credentials in the store**: manifests reference servers by name;
  keys are sealed locally in the encrypted vault as today.
- **Reversibility**: uninstall = delete the two files + remove derived
  entries from `installed.json`.

## Effort estimate

Roughly **2–3 focused days**, small surface (~5 modules):

| Piece | Effort |
|---|---|
| Manifest parse + leash clamp/validation (serde_yaml) | ½ day |
| GitHub API listing + raw fetch + SHA pin + `installed.json` | ½ day |
| `/packs` TUI flow (clone the `/mcp` UX) | ½ day |
| MCP reference → existing `/mcp` install path when missing | small — already written |
| Wiki drop-in + RAG chunking | ~zero — automatic |
| Subagent spawn keyed off installed templates | small — replaces free-form construction |

## Suggested build order

1. Manifest format + validation (no MCP) — skills gated by tools/paths only.
2. Fetcher + `/packs` browse/install flow.
3. MCP references wired to existing install machinery.
4. Ship `cybersec-analyst` as the first skill.
5. Ship a **second, non-security skill** (e.g. docs writer) to prove the
   schema wasn't tuned around one use case.

## Open decisions

- Store location(s) and whether third-party stores may be registered.
- Requires the manifest format to carry a `pack_api: 1` version field so
  future schema changes fail loudly instead of mis-installing silently.
- Cache/refresh policy for the catalog list (periodic vs. on-open).
