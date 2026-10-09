# liminal — the previous attempt (Tauri, 2025)

Research snapshot, 2026-10-08. Source: `../liminal` (PLAN.md, src/, src-tauri/src/, git log, 12 commits).

## What it was

- Started as a "transparent, pastel lavender, plate-like" single-editor window (Tauri + React + styled-components;
  TipTap, then Plate) with fast startup and writes as the MVP goal (PLAN.md:1–5).
- Pivoted to a **daily journaling app "inspired by Pile"**: days are the unit, with atomic entries inside a day, a
  chronological sidebar (dates grouped by month, entry counts), and AI-driven semantic search and linking via
  local Ollama or OpenAI. Storage moved to SQLite (PLAN.md:79–81).
- Data model (`src-tauri/src/models.rs`): `JournalEntry { id, date "YYYY-MM-DD", content (HTML), created_at,
  updated_at, entry_type, embedding }`. Templates had recurrence rules (deferred). `AiConfig` held the provider,
  endpoint, key and models.

## How far it got

- Built:
  - Daily view with multiple entries, CRUD, block reordering, custom title bar, chronological sidebar with counts.
  - Async embedding on add/update; `sqlite-vec` semantic search (commits d8ac660, a929f01, f9418b0, 4664f03).
- Planned, never built (PLAN.md:146–163, 182–197):
  - Phase 4: automatic linking by embedding similarity and summaries/auto-tags per day or entry, "to resurface
    relevant past entries without manual tagging or folder structures".
  - An Obsidian vault importer.
- About 2.3K lines (TS + Rust).

## What carries into pile

- **The day is the surface.** Your Obsidian vault agrees: 436 daily notes, with most tasks in them
  (`notes-corpus.md` §A).
- **Organization should disappear.** Liminal's own phrase was "without manual tagging or folder structures". The
  agent links, summarizes and resurfaces; you don't file.
- What changes:
  - Files on disk, not SQLite rows.
  - Markdown, not stored HTML.
  - The agent's output lives beside your text, never in it (the pile.quest lesson).
- Same pattern as pile.quest: breadth (sidebar, settings, AI config, embeddings) arrived before the core writing
  experience felt finished. Fonts, focus and typography stayed "deferred" (PLAN.md:22, 169–175).
