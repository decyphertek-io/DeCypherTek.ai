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

## Phase 2: Optional DeCypherTek Web UI + Analyst Dashboard (Extension)

Instead of integrating into third-party dashboards (e.g. a Wazuh dashboard
plugin), ship an **optional, first-party web UI for DeCypherTek**. The Wazuh
side stays what it does best: an MCP server and a data source.

### Summary

A `decyphertek serve` mode exposes a local HTTP server + web frontend. On
desktop it runs as localhost; on servers it is reached via SSH port
forwarding (`ssh -L 8443:127.0.0.1:8443 host`), which is the security model —
loopback only, no TLS/auth infrastructure in v1. When a skill with a `ui`
section is installed (and the UI is running), the install step registers that
skill's panels into the web UI — e.g. the Cyber Analyst dashboard.

### Architecture

```
┌────────────────────────────────────────────┐
│ decyphertek serve                    (new) │
│  - Rust HTTP server (axum) on 127.0.0.1    │
│  - static frontend                         │
│  - calls agent.rs / vault.rs / vector.rs   │
│    directly — the server is a façade over  │
│    functions the CLI already uses          │
└────────────────────────────────────────────┘
      desktop: localhost browser
      server:  ssh -L 8443:127.0.0.1:8443 host
```

- **UI is a view, not a second agent.** Every panel calls the same agent
  primitives the TUI uses (run loop, wiki, RAG search, chatlog, vault
  status). Terminal parity is kept by adding the analyst '/',
  `/ticket`, `/analyze`, `/report` flows as CLI commands too — the
  non-UI user gets the same brain from the terminal, so the skill works
  standalone exactly as designed.

### Skill-provided UI extensions

The manifest gains an optional declarative `ui` section, shipped in the
store alongside the rest:

```yaml
# cybersec-analyst.yml (addition)
ui:
  panels:
    - id: analyst-dashboard
      title: Cyber Analyst
      components: [tickets, chat, reports]
  reports:
    templates: [triage.md, incident-report.md, exec-summary.md]
```

Installing the skill registers the panel in the web UI's navigation;
uninstalling removes it. The report templates ship with the skill, so the
report structure arrives with the UI when both are installed. Report
outputs (markdown/PDF) are generated by the analyst subagent and stored
as ticket artifacts.

### Cyber Analyst dashboard (v1 scope)

Backed by a small local store (SQLite, encrypted in line with `vault.rs`
conventions) of tickets, merged clusters, and report artifacts:

- **Tickets** — created from alert feeds (e.g. the `wazuh` MCP server)
  or manually; **similar tickets are merged** by correlating agent,
  rule ID, MITRE technique, and time window (LLM-assisted clustering).
- **Analysis** — each ticket drives the `cybersec-analyst` skeleton
  subagent; Adminotaur hands down the task template.
- **Review requests** — analyst confirms or rejects agent findings;
  v1 is analysis + reports only. Any suggested *changes* (rules,
  remediation) require explicit human approval — human-in-the-loop is a
  v1 guarantee.
- **Reports** — rendered from the skill's templates; exportable.

### Wazuh as MCP data source (not a UI plugin)

A `wazuh` MCP server wraps the Wazuh REST API (agents, alerts, FIM,
vulnerability detector, SCA) as a hardened-container stdio server — same
pattern as GitHub/Slack. The skill references it; Adminotaur handles
registration and vaults the API credentials. This avoids coupling any
code to Wazuh's forked dashboard: future feeds (Suricata, OpenCTI, …) are
just more MCP servers pointing at the same pipeline.

### Leash invariant

The UI must not bypass existing gates: the web server calls the same
leash/permission code paths as the CLI (`tool_mcp`, write grants, vault
access). No panel may grant anything the leash does not already allow.

### Effort estimate

| Piece | Estimate |
|---|---|
| `decyphertek serve` (axum) + SSE agent streaming | ½–1 wk |
| Basic UI: chat, wiki view, run history | 1–2 wks |
| Skill `ui:` extension + panel registration on install | 2–3 days |
| Ticket store + merge/analysis/review/report flow | 1–2 wks |
| `wazuh` MCP server (first feed) | ~1 wk |
| Desktop packaging (e.g. Tauri webview wrapper) | later / optional |

**Roughly 4–6 weeks for a sellable MVP** — less than a third-party
dashboard-plugin approach, and 100% owned IP with clean monetization
(subscription/SaaS for the analyst console; free tier via the skill store).

## Phase 3: Modular UI — skill-provided panels via a declarative vocabulary

The base React UI is **static and never recompiled at skill-install time**.
Modularity lives in a runtime registry instead: installed skill manifests +
a fixed component vocabulary. A skill's UI contribution is *data*, so it
inherits the same safety model as the rest of the skill system.

### How it works

```
Build time (once, at release):
  React app → bundled → embedded in the Rust binary (include_str!
  pattern, like the wiki pages). Ships a generic PANEL RENDERER for
  the vocabulary: [list, table, chat, detail, form, chart, ...].

Run time (skill install):
  /packs install cybersec-analyst
    → writes ~/.decyphertek/skills/cybersec-analyst.yml (+ wiki page)
    → server exposes GET /api/skills (installed manifests)

On UI launch / refresh:
  React calls /api/skills
    → injects "Cyber Analyst" into the sidebar's Skills section
    → renders the panel by interpreting the manifest YAML:
        components: [tickets, chat, reports]
          →  <TicketList>  <ChatWindow>  <ReportView>
    → panel data from /api/... endpoints, backed by Rust code that
      enforces the leash exactly like the CLI
```

### Why not recompile at install

Recompiling the UI per install would require a JS toolchain on every
user machine, minutes-long installs, and version churn on every skill
update. The declarative approach costs nothing at install time and
matches the established design rule: **manifests declare, code
computes** — the same rule that keeps skill prose out of the enforced
leash now also keeps skill UI out of compiled code. (Option later: a
sandboxed Web Component runtime contract for third-party skills that
outgrow the vocabulary — opt-in, hash-verified, deferred until needed.)

### The cybersec-analyst panel, concretely

| Contribution | Lives in | How the UI sees it |
|---|---|---|
| Panel definition (`ui:` YAML) | skill manifest on disk | sidebar entry + component selection at runtime |
| Analyst persona / instructions | skill `.md` → wiki → RAG | not UI — the subagent's brain |
| Wazuh MCP reference | skill manifest | none — feeds the ticket pipeline |
| Report templates | skill dir, served via `/api/skills/.../templates` | markdown in the report view |
| Ticket / report data | local SQLite via server endpoints | fetched by the panel components |

### Edge cases designed in

- **Unknown component** in a manifest → render known components plus an
  explicit "this skill requests an unsupported widget" notice. Never
  silently drop (honesty rules extend to the UI).
- **Uninstall** → manifest removed, `/api/skills` no longer lists it,
  panel disappears on next refresh. Nothing compiled to unwind.
- **Version skew** → `pack_api: 1` + unknown-component notice fails
  loudly instead of mis-rendering.

### Effort

Vocabulary renderer (~8–10 components) adds roughly **1 week** over the
Phase 2 base; manifest `ui` lifecycle hooks ~2–3 days; skill-store
install/update flows from within the web UI ~2–3 days. Moves the MVP
estimate to **~5–7 weeks** but makes every future skill instantly
UI-capable with zero code.

### /skill custom — the skill-creation command

When no store skill fits, the user runs:

```
/skill custom "security analyst for Wazuh triage"
```

and Adminotaur drives a **research → compile → ask → implement →
verify** flow. Generative where it helps, deterministic where it must be:
the LLM does research and drafting, but manifest validation, MCP
registration, and leash clamping run as plain deterministic code on
whatever it produced — a hallucinated tool name or over-broad path
fails loudly instead of silently becoming a looser subagent.

1. **Research** — `memory_search` + `read_wiki` first (docs-first;
   skip work if a near-matching skill exists), then web research
   (`agent-browser` when installed, `web_search` as fallback) into what
   the role needs: typical tasks, tooling, data sources, candidate MCP
   servers. Output: a **capability brief**.
2. **Compile + ask to implement** — present the proposal before
   building anything:
   ```
   Proposed skill: wazuh-analyst
     tools:  read_files, web_search
     mcp:    [wazuh, agent-browser]   ← 2 servers not yet installed
     paths:  read [logs/], write []   ← least-privilege
     ui:     tickets/chat/reports panel (requires the web UI)
     wiki:   2 pages covering role workflow + tool concepts
   Proceed? / adjust? / cancel?
   ```
3. **Implement** — emit the manifest, validated against `pack_api: 1`
   by the same validator the installer uses; write wiki pages
   (auto-chunked into RAG); register missing MCP servers through the
   existing `/mcp` flow (Docker pull, vault-sealed keys, hardened
   launch, verify); clamp declared permissions against the local leash —
   narrowing silently, prompting the user on anything wider.
4. **Verify** — dry-run: spawn the skeleton subagent on a sample task
   and assert the leash lines match what was declared (the honesty
   invariant, tested rather than assumed). Report files written,
   servers registered, vectors chunked, test result.
5. **Optional publish** — `/skill custom <name> --publish` opens a PR
   to the store repo with the two files, letting the store grow
   organically from users' needs.

### agent-browser.dev as the research engine

The real-browser research capability is integrated through the doorway
that already exists: it is just another MCP server.

- Wraps the agent-browser CLI (headless-Chromium browser automation —
  navigate, snapshot, click, extract) as a hardened-container stdio
  server; tools surface as `mcp_agentbrowser_*`, gated by `tool_mcp`
  as always.
- Gives the creator (and `/research` generally) real-browser capability
  beyond `web_fetch` for reading vendor docs, dashboards, and
  bot-protected pages.
- Heavier image (bundled Chromium) and RAM than typical MCP servers;
  requires outbound network (the inverse of the `network_isolated`
  opt-in case).
- v1 research-profile rule: browser use is disabled under a locked
  `/research` site-restriction profile (simplest and safest); a
  URL-by-URL allowlist inheritance is a later refinement.
- Fallback note in skills: when bot-walls block the browser, plain
  `web_fetch` remains available.

### Sequencing

1. Skill store + `/packs` (Phases 1–3)
2. `agent-browser` MCP server — unlocks good research for everything below
3. `/skill custom` skill creator — uses 2 to author packs; seeds the store
4. Test in real use: the `cybersec-analyst` first pack is partly
   self-authored with the creator.

### Effort

| Piece | Estimate |
|---|---|
| `skill-authoring` wiki page (process, schema, least-privilege rules) | ~1 day |
| Shared manifest validator (installer + creator use the same code) | ~1 day |
| `/skill custom` flow orchestration + ask-to-implement step | 1–2 days |
| Dry-run verification harness | ~1 day |
| `--publish` store PR flow | ~1 day |
| `agent-browser` MCP server + container image | ~2–3 days |

**~1 week total** — mostly prompt/wiki authoring and glue; the heavy
machinery (MCP install, RAG, subagent spawn) already exists.

## Phase 5: Event-driven automations — triggers → agent → actions

The "n8n-shaped but minimal" feature: declarative automations on top of
machinery that already exists. If an email arrives (or a cron fires, a
webhook hits), run a configured agent with the right MCP servers and
then perform the actions. **Not** a workflow engine — no DAG, no node
marketplace, no arbitrary-code sandbox. A fixed pipeline shape:

```
trigger (imap | cron | webhook) → steps: [template/agent/http/email, ...]
```

### Why it fits with near-zero new machinery

| Concern | Already exists elsewhere in this design |
|---|---|
| MCP registration, creds, vaulting, hardened containers | `/mcp` + vault (Phases 1–2) |
| Agent execution with MCP tools | skeleton subagents / `/skill custom` |
| Web UI to configure things | `serve` mode + declarative panels (Phases 2–3) |
| Storage conventions | SQLite inside the sealed vault |

Only three genuinely new pieces are needed: triggers (a poll loop +
axum webhook routes), the step engine (an ordered list of typed steps
sharing a typed internal payload), and the forms that render each
step's YAML config schema for editing.

### Data model (~4 tables, SQLite in the vault)

```sql
credentials (id, name, kind, secret_encrypted)   -- MCP server refs, IMAP, API keys
flows       (id, name, enabled, yaml)            -- full flow definition, YAML text
trigger     (flow_id, type, config)              -- imap{host,folder,match_from}, cron, webhook{secret}
steps       (flow_id, position, type, config)    -- agent | http | email | template
runs        (id, flow_id, started_at, status, log) -- what actually ran, per step
```

Steps are an enum in Rust with a `run(ctx, config, input)` trait; a
new step type is one variant + one match arm + one small form.
Agents may invoke any MCP server the flow authorizes; tool
permissions stay clamped by the leash exactly like every other agent
path — an automation can never reach anything the leash forbids.

### Flows are authored as YAML

Same house style as the skill manifests (`serde_yaml`, Phase 1):
the stored pipeline format is YAML, parsed into typed Rust structs the
moment it loads. YAML is the authoring contract; internal SQLite
serialization and step hand-off are implementation details no one
reads. YAML buys comments, no quote/comma noise, and multi-line
prompt/body blocks (`|`) — and it diffs cleanly in git:

```yaml
name: alert-triage
trigger:
  imap:
    host: mail.example.com
    folder: INBOX
    match_from: alerts@example.com

steps:
  - type: template
    config:
      body: "Alert: {{event.subject}}"

  - type: agent            # don't touch: uses the vaulted wazuh key
    config:
      prompt: "You are a security analyst. Triage this alert."
      mcp: [wazuh]         # leashed to the granted servers only

  - type: http
    config:
      url: https://tickets.internal/api
      method: POST
      body: |
        Subject: {{agent.summary}}
        Score: {{agent.severity}}
```

### UI — AI-authored, visually reviewed, structurally edited

The pipeline format (YAML steps) is the contract; the editors are
renderers over it. No hand-built drag-and-drop canvas in v1 — nodes,
edges, free positioning and connection editing are the bulk of n8n's
engineering cost, and this pipeline is linear, so a graph editor buys
little. Instead, composition and review split cleanly:

1. **Compose by describing it** — "when an email from alerts@ arrives,
   have the analyst agent triage it, then Slack me a summary." An LLM
   compiles intent → flow YAML. Safe by construction: the same
   deterministic validator the installer uses rejects hallucinated
   step types, dangling template refs, and non-installed MCP servers
   loudly (generative where it helps, deterministic where it must be —
   the `/skill custom` rule again).
2. **Review it visually** — the stored pipeline renders as an
   auto-generated diagram (React Flow in read-only mode, or Mermaid →
   SVG): trigger → steps → actions, colored by type, **positions
   computed, never authored** so the picture can never drift from
   what actually runs. Clicking a node opens its structured editor.

```
┌──────────────┐   ┌─────────────┐   ┌──────────────┐   ┌─────────────┐
│ IMAP trigger │──▶│ 1. Template │──▶│ 2. Agent      │──▶│ 3. HTTP POST │
│ alert@ →     │   │ normalize   │   │ mcp:[wazuh]   │   │ investigate  │
└──────────────┘   └─────────────┘   └──────────────┘   └─────────────┘
```

3. **Edit structurally** — a click-to-edit drawer per node
   (prompt box, MCP multi-select from installed servers, URL/body
   template), **drag-to-reorder within the linear step list** (a list
   operation, not a graph engine), add/duplicate/delete/disable steps.
   Validation runs on every save.
4. **Run overlay (v2 slice)** — per-step run-log entries color the
   same diagram green/red per run status and show payload values on
   click: the diagram doubles as the debugging view.

Editing a connection by dragging wires stays out of scope: steps link
only through `{{event.*}}` / `{{agent.*}}` template fields, which live
inside the structured forms. If conditionals are ever needed, add an
explicit `if` step type (indented branches in both the list and the
diagram) before ever considering a free-form graph.

Plus the three CRUD pages: credentials (masked write-only), flows, run
history with per-step logs.

### Guarantees & safety properties

- Leash applies to agent steps and MCP tool use as everywhere else.
- Credentials encrypted at rest (vault conventions), decrypted only
  while a flow runs.
- Flows are opt-in, visibly enabled/disabled, and every run is logged;
  human-approval gates remain outside v1 (automation is analysis +
  notifications, like the analyst dashboard's review-first stance).

### Effort estimate

| Piece | Estimate |
|---|---|
| Step engine + dispatcher + run logging | 2–3 days |
| Triggers: cron + webhook + IMAP poller (async-imap) | ~2 days |
| Agent step wired to rmcp/MCP clients + LLM call | 1–2 days |
| UI: creds/flows/runs pages, step-list editor | 3–4 days |
| UI: AI flow composer + auto-generated diagram + node drawer | 2–3 days |
| Email action + templating + polish | ~2 days |

**Roughly ~2 weeks solo** for an MVP (webhook → agent → HTTP action
end-to-end first; IMAP trigger next; more step types are cheap).
The visual layer is ~2–3 additional days because the diagram is a
renderer over pipeline YAML — no graph storage, no layout persistence,
no connection editing.

### Sequencing

Depends on Phases 1–2 (MCP registration + vault + `serve` mode).
The first automation to build as a test case: when a webhook from the
analyst dashboard fires, an agent triages the payload, posts a
summary, and returns suggested ticket actions for a human to approve.

## Open decisions

- Store location(s) and whether third-party stores may be registered.
- Requires the manifest format to carry a `pack_api: 1` version field so
  future schema changes fail loudly instead of mis-installing silently.
- Cache/refresh policy for the catalog list (periodic vs. on-open).
- Web UI frontend stack; whether LAN deployment (with real auth) is ever
  a supported mode beyond SSH forwarding.
- Whether custom-authored (`/skill custom`) skills auto-publish upstream
  by default or always require an explicit `--publish` step (v1: always
  explicit).
- agent-browser update policy (image tag pinning vs. rolling latest).
