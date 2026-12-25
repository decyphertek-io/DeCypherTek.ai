# Executive Summary

**Initiative:** Autonomous Agent Platform — Capability Wiki, Vector Retrieval &
Containerized Self-Provisioning
**Status:** Direction set · Architecting.

---

**Decision.** Run the agent inside an **isolated container** as a self-provisioning
environment: it consults a **wiki indexed into a VectorDB**, retrieves context by
semantic search instead of file crawling, and may **build its own MCP servers,
spawn sub-agents, and download tools** it lacks — all within the sandbox.

**Why.**
- Vector search makes the wiki scale: retrieval stays fast as pages grow;
  the agent finds relevant tool docs and recipes without knowing paths upfront.
- Container isolation converts autonomy from a risk into a design assumption —
  the agent can install, build, and experiment without rooting the host.
- Self-provisioning (tools, MCP servers, sub-agents) removes the human as
  bottleneck for capability assembly, while policy stays outside the sandbox.

**Architecture.**

    host (human control plane)
    └── agent-container (isolated runtime)
        ├── workspace/          ← agent-writable area
        ├── wiki/               ← mounted read-write for drafts
        │   ├── index.md, capabilities.md, safety.md
        │   ├── tools/*.md      ← one page per tool
        │   └── recipes/*.md    ← worked, verified examples
        ├── vectordb/           ← embeddings of wiki + docs
        │   └── ingest pipeline: wiki → chunks → index (auto-rebuilt on change)
        ├── bin/                ← sandbox-installed tools (downloaded, verified)
        └── mcp-servers/        ← agent-built MCP servers & sub-agent configs

- **Retrieval-first:** every session starts from VectorDB hits on the task,
  not from reading the whole wiki.
- **Policy lives outside:** `safety.md` and `capabilities.md` are human-edited;
  the agent proposes changes, never commits them.
- **Trust ladder for everything it acquires:** downloaded tool or built server
  enters at *sandbox* status; humans promote to *trusted* after review.

**Risks (owned).**
- Container escape / host exposure → minimal mounts, no privileged mode,
  egress allowlist.
- Prompt injection via retrieved mail/docs → retrieval output is data,
  never instruction.
- Supply chain in self-downloaded tools → checksum/signature verification +
  sandbox-until-approved status.
- Stale index vs. drifting wiki → ingest pipeline hooks on wiki writes;
  index rebuild is automatic, never manual.

**Next actions.**
1. Stand up the container with VectorDB (e.g. embedded/local index) and wiki mount.
2. Author core wiki pages (`capabilities.md`, `safety.md`, `tools/himalaya.md`)
   with verified commands.
3. Build the ingest pipeline; verify retrieval answers from the index alone.
4. Onboard the agents into sepcialized ephermal container. Adminotaur is the Supervisor AI, that launches ephermal containers eith AI Agents recipes as needed. 