// The storyboards' frames. An invented day: notes from reading a book, and a meeting.
// Each frame is a pile window (title, lines in Markdown, optional sidebar, picker, notice) or a
// "files on disk" sheet, plus a caption. render.js draws them.

const K = (...keys) => keys.map((k) => `<kbd>${k}</kbd>`).join("");

// Selects a list line's text (the bullet stays outside, as pile draws a selection of whole lines).
const sel = (line) => line.replace(/^(\s*- )(.*)$/, "$1⟦$2⟧");

// ---------------------------------------------------------------------------------------------
// The day page, days/2026-10-29.md

const DAY = "Thursday, 29 October 2026";
const L = {
  slept: "Slept badly; coffee at seven and straight into the book.",
  reading: "## Reading: How Big Things Get Done, ch. 3–4",
  plans: "- Plans fail in delivery, not in planning: make the plan the long part, the build the short one.",
  pixar: "- Pixar storyboards a film about eight times before anyone animates; a drawing is cheap to change.",
  risk: "- The risk lives in the build, so keep the build window short: think slow, act fast.",
  refc: "- Reference-class forecasting: ask how long projects like this took, not how long this one should.",
  fat: "- Overruns are fat-tailed: the danger isn't one bad week, it's one bad year.",
  meeting: "## Library kiosk meeting, 14:00",
  maya: "- Maya: the pilot slips again unless the vendor ships card readers by 20 Nov.",
  decided: "- Decided: test with two kiosks, not five.",
  tom: "- Ask Tom for last year's install times (reference class!)",
  todo: "- [ ] Draft the one-page plan by Monday",
};
const THINK = "../notes/Think slow, act fast.md";
const REF = "../notes/Reference class forecasting.md";
const linkThink = `- [Plans fail in delivery, not in planning](<${THINK}>)`;
const linkRef = `- [Reference-class forecasting](<${REF}>)`;

const dayBefore = [L.slept, "", L.reading, "", L.plans, L.pixar, L.risk, L.refc, L.fat, "", L.meeting, "", L.maya, L.decided, L.tom, L.todo];

// The thread note, threads/2026-10-29 1415.md, and its rows in the card (bars from the edit log).
const ANSWER = {
  quote: "> Ask Tom for last year's install times (reference class!)",
  ask: "what should I ask Tom for, exactly, so it works as a reference class?",
  lead: "Ask for every kiosk install in the last two years, not only the smooth ones:",
  a1: "- The date each was ordered, delivered and working, so you see the spread.",
  a2: "- What slipped and why: hardware, network, or sign-off.",
  a3: "- How many sites were in each batch; batches behave differently from one-offs.",
  close: "Then plan on the middle of that spread, and treat the slow end as the warning.",
};
const threadRows = (selected) => [
  { t: ANSWER.quote, bar: "meta" },
  "",
  { t: ANSWER.ask, bar: "you" },
  "",
  { t: ANSWER.lead, bar: "agent" },
  "",
  { t: selected ? sel(ANSWER.a1) : ANSWER.a1, bar: "agent" },
  { t: selected ? sel(ANSWER.a2) : ANSWER.a2, bar: "agent" },
  { t: selected ? sel(ANSWER.a3) + "‸" : ANSWER.a3, bar: "agent" },
  "",
  { t: ANSWER.close, bar: "agent" },
];
const THREAD_FOOT = "⌘↩ to send · Esc to go back · ⌘⌫ to delete"; // pad/thread.rs:922
const linkAnswer = `- [What to ask Tom for, so it's a reference class](<${REF}>)`;

// notes/Reference class forecasting.md, as it grows.
const refNote0 = [
  "From Kahneman, via the [planning fallacy](<Planning fallacy.md>) chapter: take the outside view first.",
  "",
  "- Pick the class (projects like this), get its spread, then adjust for what's special.",
];
const refNote1 = [...refNote0, "", L.refc];
const refNote2 = [...refNote1, "", ANSWER.a1, ANSWER.a2, ANSWER.a3];
const TOMLINE = "- Tom: 11 installs since 2024; median 19 days from delivery to working, slowest 61.";
const refNote3 = [...refNote2, "", TOMLINE];

const thinkNote = [L.plans, L.pixar, L.risk];
const fatNote = [
  "Big projects don't overrun a little; a few overrun enormously, and the average hides them.",
  "",
  "- Plan for the tail: what would a one-year slip cost, and could we stop early?",
];

// notes/Kiosk pilot plan.md, the draft.
const PLAN_H1 = "# One-page plan: kiosk pilot";
const planThink = "- [Plans fail in delivery, not in planning](<Think slow, act fast.md>)";
const planAnswer = "- [What to ask Tom for, so it's a reference class](<Reference class forecasting.md>)";
const planFat = "- [Fat tails](<Fat tails.md>)";
const planTom = "- [Our plan said 10 days; the reference class says 19](<Reference class forecasting.md>)";

// The second day, days/2026-11-02.md
const DAY2 = "Monday, 2 November 2026";
const day2 = (linked) => [
  "Rain. Tom sent the install log at last.",
  "",
  "## Kiosk pilot",
  "",
  linked ? `- [Our plan said 10 days; the reference class says 19](<${REF}>)‸` : sel(TOMLINE) + "‸",
  "- Maya agrees to move go-live to 7 Dec if the readers are late.",
  "- [ ] Rewrite the schedule part of the plan",
];

// Peek cards.
const peek = (name, path, lines, extra = {}) =>
  card({
    head: `<span>${name}</span><span>${path}</span>`,
    lines,
    foot: "Esc to go back · gd to open it · ⌘⇧-click in a new window",
    ...extra,
  });

// The Connections tab (labelled "Links": four names don't fit the 240 px sidebar).
const conn = (rows) => rows.map((r) => {
  if (r.head) return `<div class="sb-head">${r.head}</div>`;
  if (r.empty) return `<div class="sb-empty">${r.empty}</div>`;
  return `<div class="sb-row${r.on ? " sel" : ""}"><div class="where">${r.where}${r.heading ? ` <span class="heading">› ${r.heading}</span>` : ""}</div><div class="line">${r.line}</div></div>`;
}).join("");
const a = (t) => `<a>${t}</a>`;
const refConnections = (withDay2, withPlan, on = 0) => conn([
  { head: `Links here · ${2 + (withDay2 ? 1 : 0) + (withPlan ? 1 : 0) + 1}` },
  { where: "Thu 29 Oct 2026", heading: "Reading: How Big Things Get Done, ch. 3–4", line: "• " + a("Reference-class forecasting"), on: on === 0 },
  { where: "Thread on Thu 29 Oct 2026 · 14:15", heading: "", line: "• " + a("What to ask Tom for, so it's a reference class"), on: on === 1 },
  ...(withDay2 ? [{ where: "Mon 2 Nov 2026", heading: "Kiosk pilot", line: "• " + a("Our plan said 10 days; the reference class says 19") }] : []),
  ...(withPlan ? [{ where: "notes/Kiosk pilot plan.md", heading: "Schedule", line: "• " + a("Our plan said 10 days; the reference class says 19") }] : []),
  { where: "Mon 12 Oct 2026", heading: "Planning", line: "Kahneman's outside view: see " + a("Reference class forecasting") },
  { head: "Links from here · 1" },
  { where: "notes/Planning fallacy.md", heading: "", line: "From Kahneman, via the " + a("planning fallacy") + " chapter…" },
  { head: "Stems" },
  { empty: "None" },
]);

// The ⌘P picker's footer, with the two new modifiers.
const PICKER_NOTE = '↩ open · ⌘↩ new window · <span class="new">⌥↩ peek · ⌘⇧↩ link here</span>';
const fatPicker = {
  query: "fat",
  listWidth: 511,
  previewWidth: 705,
  list: [
    { on: true, html: '<span class="q">notes/</span><span class="m">Fat</span> tails.md' },
    { html: '<span class="q">notes/</span>Think slow, act <span class="m">fa</span>s<span class="m">t</span>.md' },
    { html: '<span class="q">Thu 29 Oct 2026 · </span>Slept badly; co<span class="m">f</span>fee <span class="m">at</span> seven…' },
  ],
  preview: [...fatNote.map((t) => t.startsWith("- ") ? { html: '<span class="mk">- </span>' + t.slice(2) } : t)],
  note: PICKER_NOTE,
};

const draft = (opts = {}) => [
  PLAN_H1,
  "",
  "## Why two kiosks, not five",
  "",
  opts.thinkCaret ? planThink.replace(")", "‸)") : planThink,
  ...(opts.fat === "caret" ? [planFat + "‸"] : opts.fat === "empty" ? ["- ‸"] : opts.fat ? [planFat] : []),
  "",
  "## Schedule",
  "",
  ...(opts.para ? [opts.para, ""] : []),
  opts.tomCaret ? planTom.replace(")", "‸)") : opts.answer ? planAnswer : planTom,
];

// ---------------------------------------------------------------------------------------------

const FRAMES = [
  // ---- 1. Stem a selection ----
  {
    id: "1-1-select",
    title: DAY,
    lines: [L.slept, "", L.reading, "", sel(L.plans), sel(L.pixar), sel(L.risk) + "‸", L.refc, L.fat, "", L.meeting, "", L.maya, L.decided, L.tom, L.todo],
    caption: { n: "1.1", text: "Select the three lines that belong together, as you'd select anything.", keys: `Mouse or ${K("⇧", "↓")} · Vim: ${K("V")} ${K("j")}${K("j")}` },
  },
  {
    id: "1-2-prompt",
    title: DAY,
    lines: [L.slept, "", L.reading, "", sel(L.plans), sel(L.pixar),
      { t: sel(L.risk) + "‸", after: stemMenu({ left: 300, verb: "Move 3 lines to", name: ".", rows: [{ l: "No stems of this day yet", d: "", muted: true }], sentence: "Plans fail in delivery, not in planning", hint: "a name after the dot: a note for this day · no dot: a lasting note in notes/" }) },
      L.refc, L.fat, "", L.meeting, "", L.maya, L.decided, L.tom, L.todo],
    caption: { n: "1.2", text: "The name field opens at the caret, the same list as typing <code>[[</code>. It starts with a dot (a note for this day). Under it, the link's text, suggested from the first line: one sentence.", keys: `${K("⌥", "⌘", "N")} · Vim, in Visual mode: ${K("Space")} ${K("n")}` },
  },
  {
    id: "1-3-name",
    title: DAY,
    lines: [L.slept, "", L.reading, "", sel(L.plans), sel(L.pixar),
      { t: sel(L.risk) + "‸", after: stemMenu({ left: 300, verb: "Move 3 lines to", name: "Think slow, act fast", rows: [{ l: "New note Think slow, act fast", d: "notes/Think slow, act fast.md", create: true, on: true }], sentence: "Plans fail in delivery, not in planning", hint: "↩ move them · ⇥ choose, then edit the link text · Esc cancel" }) },
      L.refc, L.fat, "", L.meeting, "", L.maya, L.decided, L.tom, L.todo],
    caption: { n: "1.3", text: "Delete the dot and type a name: this idea outlives the day, so it's a lasting note in <code>notes/</code>. Nothing by that name exists, so the one row is <b>New note</b>.", keys: `type the name, then ${K("↩")}` },
  },
  {
    id: "1-4-result",
    title: DAY,
    notice: "Moved 3 lines to notes/Think slow, act fast.md · gd opens it · ⌘Z puts them back",
    lines: [L.slept, "", L.reading, "", linkThink + "‸", L.refc, L.fat, "", L.meeting, "", L.maya, L.decided, L.tom, L.todo],
    caption: { n: "1.4", text: "The three lines are gone from the day; one link to the new note stands where they were, with the suggested sentence as its text. You stay where you were. (The caret is on the link, so pile shows its Markdown; elsewhere you'd see only the blue text.)" },
  },
  {
    id: "1-5-peek",
    title: DAY,
    lines: [L.slept, "", L.reading, "",
      { t: linkThink.replace(")", "‸)"), after: peek("Think slow, act fast", "notes/Think slow, act fast.md", thinkNote) },
      L.refc, L.fat, "", L.meeting, "", L.maya, L.decided, L.tom, L.todo],
    caption: { n: "1.5", text: "To check what went where without leaving the day: peek. The note opens in a card under the line, like a thread's card. Esc closes it; <code>gd</code> or ⌘-click opens the note itself.", keys: `${K("⌥")}-click the link · Vim: ${K("K")} on it` },
  },
  {
    id: "1-6-disk",
    heading: "1.6 · On disk: one gesture changed one file and made one",
    disk: [
      { path: "days/2026-10-29.md", tag: "before", lines: ["~---", "~id: 01JBDAY0000000000000000001", "~created: 2026-10-29", "~---", " ", ` ${L.slept}`, " ", ` ${L.reading}`, " ", `-${L.plans}`, `-${L.pixar}`, `-${L.risk}`, ` ${L.refc}`, ` ${L.fat}`, " ", ` ${L.meeting}`, " ", " …"] },
      { path: "days/2026-10-29.md", tag: "after", lines: ["~---", "~id: 01JBDAY0000000000000000001", "~created: 2026-10-29", "~---", " ", ` ${L.slept}`, " ", ` ${L.reading}`, " ", `+${linkThink}`, ` ${L.refc}`, ` ${L.fat}`, " ", ` ${L.meeting}`, " ", " …"] },
      { path: "notes/Think slow, act fast.md", tag: "new file", wide: true, lines: ["+---", "+id: 01JBF3K7Q9X2M4N6P8R0S1T2V3", "+created: 2026-10-29T10:41:07+00:00", "+---", "+", ...thinkNote.map((l) => "+" + l)] },
    ],
    caption: { n: "1.6", text: "The note is written first, then the day (a crash between the two leaves the lines in both, never in neither). The note holds no link back to the day: where it came from is worked out when you ask (Connections, storyboard 3). ⌘Z in the day brings the lines back; the note keeps its copy and a notice says so." },
  },
  {
    id: "1-7-append",
    title: DAY,
    lines: [L.slept, "", L.reading, "", linkThink,
      { t: sel(L.refc) + "‸", after: stemMenu({ left: 300, verb: "Move 1 line to", name: "ref", rows: [
        { l: "Reference class forecasting", d: "notes/Reference class forecasting.md", on: true },
        { l: "Reading list", d: "notes/Reading list.md" },
        { l: "New note ref", d: "notes/ref.md", create: true },
      ], sentence: "Reference-class forecasting", hint: "↩ add it at the end of Reference class forecasting · Esc cancel" }) },
      L.fat, "", L.meeting, "", L.maya, L.decided, L.tom, L.todo],
    caption: { n: "1.7", text: "Variant: the idea already has a note. Same keys; type a few letters and the existing note is the first row. Choosing it adds the line at that note's end instead of making a new one.", keys: `${K("⌥", "⌘", "N")} · Vim: ${K("V")} ${K("Space")} ${K("n")} · ${K("r")}${K("e")}${K("f")} ${K("↩")}` },
  },
  {
    id: "1-8-append-disk",
    heading: "1.8 · On disk: the line moved to the end of a note that already existed",
    disk: [
      { path: "notes/Reference class forecasting.md", tag: "before", lines: ["~---", "~id: 01JAZ8W1C5D7E9G2H4J6K8M0N2", "~created: 2026-10-12T21:05:44+00:00", "~---", " ", ...refNote0.map((l) => " " + l)] },
      { path: "notes/Reference class forecasting.md", tag: "after", lines: ["~---", "~id: 01JAZ8W1C5D7E9G2H4J6K8M0N2", "~created: 2026-10-12T21:05:44+00:00", "~---", " ", ...refNote0.map((l) => " " + l), "+", "+" + L.refc] },
      { path: "days/2026-10-29.md", tag: "after (only this line changed)", wide: true, lines: [` ${L.reading}`, " ", ` ${linkThink}`, `-${L.refc}`, `+${linkRef}`, ` ${L.fat}`] },
    ],
    caption: { n: "1.8", text: "Appended after a blank line; nothing else in either file changes. The frontmatter (<code>id</code>, <code>created</code>) is never rewritten." },
  },

  // ---- 2. Answer → stem ----
  {
    id: "2-1-answer",
    title: DAY,
    lines: [linkRef, L.fat, "", L.meeting, "", L.maya, L.decided,
      { t: "- ⟪Ask Tom for last year's install times (reference class!)⟫", dot: true, after: card({ lines: threadRows(true), foot: THREAD_FOOT }) },
      L.todo, "", "", "", "", "", "", "", "", "", ""],
    columnStyle: "padding-top:8px",
    caption: { n: "2.1", text: "A thread on the meeting line (⌘L). You asked; the agent answered in the card (blue bars: its lines; grey: yours). Edit the answer if you like, then select the part worth keeping, inside the card.", keys: `Mouse or ${K("⇧", "↓")} in the card · Vim: ${K("V")} ${K("j")}${K("j")}` },
  },
  {
    id: "2-2-prompt",
    title: DAY,
    lines: [linkRef, L.fat, "", L.meeting, "", L.maya, L.decided,
      { t: "- ⟪Ask Tom for last year's install times (reference class!)⟫", dot: true,
        after: card({ lines: threadRows(true), foot: THREAD_FOOT }) + stemMenu({ left: 250, top: 258, verb: "Move 3 lines to", name: "ref", rows: [
          { l: "Reference class forecasting", d: "notes/Reference class forecasting.md", on: true },
          { l: "Reading list", d: "notes/Reading list.md" },
          { l: "New note ref", d: "notes/ref.md", create: true },
        ], sentence: "What to ask Tom for, so it's a reference class", editing: true, hint: "↩ add them at the end of Reference class forecasting · Esc cancel" }) },
      L.todo, "", "", "", "", "", "", "", "", "", ""],
    columnStyle: "padding-top:8px",
    caption: { n: "2.2", text: "The same key, in the card. Here the first line wouldn't make a good link, so after choosing the note with ⇥ you write the sentence yourself.", keys: `${K("⌥", "⌘", "N")} · Vim: ${K("Space")} ${K("n")} · ${K("r")}${K("e")}${K("f")} ${K("⇥")} type ${K("↩")}` },
  },
  {
    id: "2-3-result",
    title: DAY,
    notice: "Added 3 lines to notes/Reference class forecasting.md · ⌘Z puts them back here",
    lines: [linkRef, L.fat, "", L.meeting, "", L.maya, L.decided,
      { t: "- ⟪Ask Tom for last year's install times (reference class!)⟫", dot: true, after: card({ lines: [
        { t: ANSWER.quote, bar: "meta" }, "", { t: ANSWER.ask, bar: "you" }, "", { t: ANSWER.lead, bar: "agent" }, "",
        { t: linkAnswer + "‸", bar: "you" }, "", { t: ANSWER.close, bar: "agent" },
      ], foot: THREAD_FOOT }) },
      L.todo, "", "", "", "", "", "", "", "", "", ""],
    columnStyle: "padding-top:8px",
    caption: { n: "2.3", text: "In the thread, the three lines became a link to the note (your edit, grey bar). The thread keeps the conversation and now points to where its useful part lives. The agent wrote nothing in your notes: this was your gesture, so “one writer per file” holds." },
  },
  {
    id: "2-4-note",
    title: "Reference class forecasting",
    lines: [...refNote1, "", { t: ANSWER.a1, bar: "agent" }, { t: ANSWER.a2, bar: "agent" }, { t: ANSWER.a3 + "‸", bar: "agent" }],
    caption: { n: "2.4", text: "The note (<code>gd</code> on the link). The three lines arrived at its end. <b>Open question</b>: pages show no author bars today; if a move carries who wrote each line through the edit log, these could keep the agent's blue bar, so you can see what you haven't yet rewritten in your own words. [INFERENCE: needs S3 to move log attribution with the lines.]" },
  },
  {
    id: "2-5-disk",
    heading: "2.5 · On disk: the thread note and the note",
    disk: [
      { path: "threads/2026-10-29 1415.md", tag: "before", lines: ["~---", "~id: 01JBG0T5R2E7A9D1F3H5K7M9P1", "~created: 2026-10-29T14:15:22+00:00", "~---", " ", ...[ANSWER.quote, "", ANSWER.ask, "", ANSWER.lead, ""].map((l) => " " + l), "-" + ANSWER.a1, "-" + ANSWER.a2, "-" + ANSWER.a3, " ", " " + ANSWER.close] },
      { path: "threads/2026-10-29 1415.md", tag: "after", lines: ["~---", "~id: 01JBG0T5R2E7A9D1F3H5K7M9P1", "~created: 2026-10-29T14:15:22+00:00", "~---", " ", ...[ANSWER.quote, "", ANSWER.ask, "", ANSWER.lead, ""].map((l) => " " + l), "+" + linkAnswer, " ", " " + ANSWER.close] },
      { path: "notes/Reference class forecasting.md", tag: "after", wide: true, lines: [" …", " " + L.refc, "+", "+" + ANSWER.a1, "+" + ANSWER.a2, "+" + ANSWER.a3] },
    ],
    caption: { n: "2.5", text: "Same rules as a day page: the note first, then the thread, one undoable edit. The link in the thread is <code>../notes/…</code> because threads live in <code>threads/</code>." },
  },

  // ---- 3. Connections that say where ----
  {
    id: "3-1-connections",
    title: "Reference class forecasting",
    sidebar: { tab: "Links", html: refConnections(false, false, 0) },
    lines: [...refNote2],
    caption: { n: "3.1", text: "In the note, the sidebar's new <b>Connections</b> tab (labelled <b>Links</b>: “Connections” doesn't fit beside the other three in the 240 px sidebar). Every page that links here, each with the heading it sits under and the line that links, found by searching the folder, nothing stored. Below: links out, and stems.", keys: `${K("⌃", "⌘", "4")} · Vim: ${K("Space")} ${K("l")} · ${K("↑")}${K("↓")} to move` },
  },
  {
    id: "3-2-opened",
    title: DAY,
    sidebar: { tab: "Links", html: conn([
      { head: "Links here" }, { empty: "None" },
      { head: "Links from here · 2" },
      { where: "notes/Think slow, act fast.md", heading: "Reading: How Big Things Get Done, ch. 3–4", line: "• " + a("Plans fail in delivery, not in planning") },
      { where: "notes/Reference class forecasting.md", heading: "Reading: How Big Things Get Done, ch. 3–4", line: "• " + a("Reference-class forecasting"), on: true },
      { head: "Stems" }, { empty: "None" },
      { head: "Threads" },
      { where: "threads/2026-10-29 1415.md", heading: "Library kiosk meeting, 14:00", line: "Ask Tom for last year's install times…" },
    ]) },
    lines: [L.slept, "", L.reading, "", linkThink, { t: "- ‸" + linkRef.slice(2), hit: true }, L.fat, "", L.meeting, "", L.maya, L.decided, { t: "- ⟪Ask Tom for last year's install times (reference class!)⟫", dot: true }, L.todo],
    caption: { n: "3.2", text: "↩ or a click on the first row opens the day at that line, the caret on it and the line tinted for a moment, the way a text search hit lands. ⌘[ goes back to the note. The tab now shows the day's own connections.", keys: `${K("↩")} or click · back: ${K("⌘", "[")}` },
  },

  // ---- 4. Peek, and insert a link from the picker ----
  {
    id: "4-1-peek",
    title: "Kiosk pilot plan",
    lines: [PLAN_H1, "", "## Why two kiosks, not five", "",
      { t: planThink.replace(")", "‸)"), after: peek("Think slow, act fast", "notes/Think slow, act fast.md", thinkNote) },
      "", "## Schedule", "", planAnswer, "", "", "", "", "", ""],
    caption: { n: "4.1", text: "Writing a draft, built from links. ⌥-click a link (Vim: <code>K</code> on it) and the note opens in a card under the line, the same card as a thread's. Read it, copy from it, write above it. Esc closes it; ⌥-click elsewhere moves it.", keys: `${K("⌥")}-click · Vim: ${K("K")} · close: ${K("Esc")}` },
  },
  {
    id: "4-2-picker",
    title: "Kiosk pilot plan",
    lines: draft({ fat: "empty", answer: true }),
    picker: fatPicker,
    caption: { n: "4.2", text: "On an empty line, ⌘P as always. Two new keys in the picker (listed in its footer): ⌘⇧↩ puts a link to the chosen note at the caret; ⌥↩ peeks it first, without linking.", keys: `${K("⌘", "P")} · ${K("f")}${K("a")}${K("t")} · ${K("⌘", "⇧", "↩")}` },
  },
  {
    id: "4-3-inserted",
    title: "Kiosk pilot plan",
    lines: draft({ fat: "caret", answer: true }),
    caption: { n: "4.3", text: "The link is written at the caret, relative to this note, its text the note's name: one edit, one ⌘Z. The picker is now the way to gather sources for a draft, one link at a time, without leaving the keyboard." },
  },
  {
    id: "4-4-picker-peek",
    title: "Kiosk pilot plan",
    lines: [PLAN_H1, "", "## Why two kiosks, not five", "", planThink,
      { t: "- ‸", after: peek("Fat tails", "notes/Fat tails.md", fatNote, { foot: "Esc to go back · ⌘⇧↩ to link it here · gd to open it" }) },
      "", "## Schedule", "", planAnswer, "", "", "", ""],
    caption: { n: "4.4", text: "Variant: ⌥↩ in the picker instead. The note peeks under the caret's line and nothing is written; ⌘⇧↩ from the card links it after all, Esc leaves it.", keys: `${K("⌘", "P")} · ${K("f")}${K("a")}${K("t")} · ${K("⌥", "↩")}` },
  },

  // ---- 5. The whole method ----
  {
    id: "5-1-write",
    title: DAY,
    lines: [...dayBefore.slice(0, -1), L.todo + "‸"],
    caption: { n: "5.1", text: "<b>Write in the day.</b> Reading notes and a meeting, as they come. No names, no filing." },
  },
  {
    id: "5-2-stem",
    title: DAY,
    lines: [L.slept, "", L.reading, "", sel(L.plans), sel(L.pixar),
      { t: sel(L.risk) + "‸", after: stemMenu({ left: 300, verb: "Move 3 lines to", name: "Think slow, act fast", rows: [{ l: "New note Think slow, act fast", d: "notes/Think slow, act fast.md", create: true, on: true }], sentence: "Plans fail in delivery, not in planning", hint: "↩ move them · ⇥ choose, then edit the link text · Esc cancel" }) },
      L.refc, L.fat, "", L.meeting, "", L.maya, L.decided, L.tom, L.todo],
    caption: { n: "5.2", text: "<b>Stem what matters.</b> Select, ⌥⌘N, name it. The lines move to a note; a one-sentence link stays in the day. A thread's answer stems the same way.", keys: `${K("⌥", "⌘", "N")} · Vim: ${K("Space")} ${K("n")}` },
  },
  {
    id: "5-3-again",
    title: DAY2,
    notice: "Added 1 line to notes/Reference class forecasting.md · ⌘Z puts it back",
    lines: day2(true),
    caption: { n: "5.3", text: "<b>Days later, the same idea again.</b> Tom's numbers go into the note that already exists. Each day keeps a link where the lines were." },
  },
  {
    id: "5-4-collects",
    title: "Reference class forecasting",
    sidebar: { tab: "Links", html: refConnections(true, false, 2) },
    lines: [...refNote3],
    caption: { n: "5.4", text: "<b>The note collects.</b> Its lines came from two days and a thread; Connections shows each place, at its line, under its heading. Nobody kept that list: it's worked out from the links." },
  },
  {
    id: "5-5-draft",
    title: "Kiosk pilot plan",
    lines: [PLAN_H1, "", "## Why two kiosks, not five", "", planThink, "- ‸", "", "## Schedule", "", planTom],
    picker: fatPicker,
    caption: { n: "5.5", text: "<b>Start a draft from links.</b> A new note; headings for the outline; under each, ⌘P and ⌘⇧↩ to bring in the notes it draws on.", keys: `${K("⌘", "N")} · ${K("⌘", "P")} … ${K("⌘", "⇧", "↩")}` },
  },
  {
    id: "5-6-write-from",
    title: "Kiosk pilot plan",
    lines: [PLAN_H1, "", "## Why two kiosks, not five", "", planThink, planFat, "", "## Schedule", "",
      "We'll plan on 19 working days per kiosk, not 10: the middle of the last 11 installs. If either kiosk passes 40 days, we stop and find out why before ordering more.‸",
      "",
      { t: planTom, after: peek("Reference class forecasting", "notes/Reference class forecasting.md", refNote3) },
      "", "", "", "", "", "", "", ""],
    caption: { n: "5.6", text: "<b>Write from it, with peeks open.</b> ⌥-click a link to read the note under it; write your own paragraph above; delete the link once the paragraph stands on its own. ⌘L on a paragraph asks the agent to check it.", keys: `${K("⌥")}-click · Vim: ${K("K")}` },
  },
];
