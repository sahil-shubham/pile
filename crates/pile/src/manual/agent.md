pile has an agent you can ask about what you've written. It's optional: nothing of yours goes anywhere until you set it up and send a question.

## Asking

Select some text, or put the caret on a line, and press ⌘L (Go → Ask About Selection). pile starts a thread: a note in `threads/`, named for the minute, that begins with what you selected as a quote and opens in a card under that line. Write your question in it and press ⌘↩. The answer streams into the same note; ⌘. stops it and keeps what arrived, and ⎋ closes the card. A dot beside the line marks the thread, ⌘L there opens it again, and the sidebar's Threads tab lists the page's threads. ⌘⌫ in the card puts the thread in the Trash.

Each ⌘↩ sends the whole note as it stands, so the note is the conversation: edit any of it, the agent's replies included, before you send again.

## What it can do

The agent is sent the page the thread is about, as it is on screen, and the thread. With its tools it can list, read and search the files in your pile, read the skills in `agent/skills/`, and read this manual. It can't read `.pile/`, files that look like secrets (`.env*`, `*.pem`, `*.key`, `id_*`) or anything outside your pile but the page the thread is about, and it can't change your pages: you copy what you want. The one thing it writes is `agent/feedback.md`, when you tell it something about pile itself.

Give it a character by writing `agent/SOUL.md`. Teach it a task with a skill: a folder in `agent/skills/` holding a `SKILL.md` whose frontmatter has a `name` and a `description`. The agent sees the list and reads a skill when it needs it.

## Setting it up

The first ⌘↩ asks for an OpenRouter key, made at openrouter.ai/keys, and a model. pile sends only to providers that keep nothing, and keeps the key in your Keychain. ⎋ leaves the setup with your question still in its note; Settings → Agent connects later. Settings asks OpenRouter which models keep nothing the first time it opens.

A model server on your own Mac, such as Ollama or LM Studio, needs no key: put its address and model under `agent` in `.pile/settings.json`, such as `"base_url": "http://localhost:11434/v1"` for Ollama. pile can't tell where such a server sends your words.
