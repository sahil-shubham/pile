// Draws one frame of the storyboards (frames.js) as pile would show it.
// Open index.html?f=<frame id>. Lines are written as Markdown source; the renderer shows them in
// pile's page mode: markers and link destinations hidden, except on the line holding the caret.
//
// Marks inside a line (not Markdown, mockup only):
//   ‸        the caret
//   ⟦ … ⟧    selected text
//   ⟪ … ⟫    a thread's text (the amber highlighter)

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

// One line's inline content. `reveal`: the caret's line, where pile shows link syntax.
function inline(src, reveal) {
  let out = "";
  let sel = false, thr = false;
  let i = 0;
  const text = (t, cls) => {
    if (!t) return;
    const c = [cls, sel && "sel", thr && "thr"].filter(Boolean).join(" ");
    out += c ? `<span class="${c}">${esc(t)}</span>` : esc(t);
  };
  let buf = "";
  const flush = () => { text(buf); buf = ""; };
  while (i < src.length) {
    const ch = src[i];
    if (ch === "‸") { flush(); out += '<span class="caret"></span>'; i++; continue; }
    if (ch === "⟦") { flush(); sel = true; i++; continue; }
    if (ch === "⟧") { flush(); sel = false; i++; continue; }
    if (ch === "⟪") { flush(); thr = true; i++; continue; }
    if (ch === "⟫") { flush(); thr = false; i++; continue; }
    if (ch === "[") {
      const m = /^\[([^\]]*)\]\((<[^>]*>|[^)]*)\)/.exec(src.slice(i));
      if (m) {
        flush();
        if (reveal) text("[", "mk");
        // The link text may hold marks of its own.
        let inner = m[1];
        for (const c of inner) {
          if (c === "‸") out += '<span class="caret"></span>';
          else if (c === "⟦") sel = true;
          else if (c === "⟧") sel = false;
          else if (c === "⟪") thr = true;
          else if (c === "⟫") thr = false;
          else text(c, "link-ch");
        }
        if (reveal) { text("](", "mk"); text(m[2].replace(/‸/g, ""), "url"); text(")", "mk"); }
        if (m[2].includes("‸")) out += '<span class="caret"></span>';
        i += m[0].length;
        continue;
      }
    }
    if (src.startsWith("**", i)) {
      const end = src.indexOf("**", i + 2);
      if (end > 0) {
        flush();
        if (reveal) text("**", "mk");
        out += "<b>";
        out += inline(src.slice(i + 2, end), reveal);
        out += "</b>";
        if (reveal) text("**", "mk");
        i = end + 2;
        continue;
      }
    }
    buf += ch;
    i++;
  }
  flush();
  // Link characters were emitted one by one; each becomes a link-coloured run.
  return out.replace(/<span class="link-ch( [^"]*)?">([^<]*)<\/span>/g, (_, c, t) => `<a class="link${c || ""}">${t}</a>`);
}

// One source line as a row. `line` is a string or {t, bar, hit, dot, dim, after}.
function row(line) {
  const o = typeof line === "string" ? { t: line } : line;
  let t = o.t;
  const reveal = t.includes("‸");
  let cls = ["row"];
  let m;
  if ((m = /^(#{1,3}) (.*)$/.exec(t))) { cls.push("h" + m[1].length); t = (reveal ? "\u0000" + m[1] + " " : "") + m[2]; }
  else if ((m = /^(\s*)- \[ \] (.*)$/.exec(t))) { cls.push("task"); t = m[2]; }
  else if ((m = /^(\s*)- (.*)$/.exec(t))) { cls.push("li"); if (m[1].length >= 2) cls.push("l2"); t = m[2]; }
  else if ((m = /^> ?(.*)$/.exec(t))) { cls.push("quote"); t = m[1]; }
  if (o.hit) cls.push("hit");
  if (o.dim) cls.push("dim");
  let body = t.startsWith("\u0000")
    ? `<span class="mk">${esc(t.slice(1, t.indexOf(" ") + 1))}</span>` + inline(t.slice(t.indexOf(" ") + 1), reveal)
    : inline(t, reveal);
  const bar = o.bar ? `<span class="bar ${o.bar}"></span>` : "";
  const dot = o.dot ? '<span class="tdot"></span>' : "";
  let html = `<div class="${cls.join(" ")}">${bar}${dot}${body || ""}</div>`;
  if (o.after) html += `<div class="anchor">${o.after}</div>`;
  return html;
}

const rows = (lines) => lines.map(row).join("");

// The stem's name field: a small menu at the caret, like the [[ list, with the link text below.
function stemMenu({ left = 0, top = 2, verb, name, rows: items, sentence, editing, hint }) {
  const r = items.map((it) =>
    `<div class="mrow${it.on ? " on" : ""}"><span class="l${it.create ? " create" : ""}${it.muted ? " muted" : ""}">${esc(it.l)}</span><span class="d">${esc(it.d || "")}</span></div>`
  ).join("");
  return `<div class="menu" style="left:${left}px;top:${top}px">
    <div class="field"><span class="label">${esc(verb)}</span><span class="value">${esc(name)}${editing ? "" : '<span class="caret"></span>'}</span></div>
    ${r}
    <div class="sentence"><span class="label">Link text</span><span class="value${editing ? " editing" : ""}">${esc(sentence)}${editing ? '<span class="caret"></span>' : ""}</span></div>
    <div class="hint">${hint}</div>
  </div>`;
}

// A card under a line: the thread card, or a peek (same card, a note in it).
function card({ head, lines, foot, footMuted, top = 4, left = 0, width }) {
  const h = head ? `<div class="card-head">${head}</div>` : "";
  return `<div class="card" style="top:${top}px;left:${left}px;${width ? `width:${width}px;` : ""}">${h}<div class="card-body">${rows(lines)}</div><div class="foot${footMuted ? " muted" : ""}">${foot}</div></div>`;
}

function picker({ query, list, preview, note, listWidth = 760, previewWidth = 0 }) {
  const items = list.map((it) => `<div class="prow${it.on ? " on" : ""}"><span>${it.html}</span></div>`).join("");
  const pv = preview
    ? `<div class="preview" style="width:${previewWidth}px">${preview.map((l) => `<div class="pl${l.h ? " h" : ""}">${l.html ?? esc(l)}</div>`).join("")}</div>`
    : "";
  return `<div class="picker-wrap"><div class="picker">
    <div class="input"><div class="field">${esc(query)}<span class="caret"></span></div></div>
    <div class="lists"><div class="list" style="width:${listWidth}px">${items}</div>${pv}</div>
    ${note ? `<div class="note">${note}</div>` : ""}
  </div></div>`;
}

function sidebar({ tab, html }) {
  const tabs = ["Files", "Outline", "Threads", "Links"]
    .map((t) => `<span class="${t === tab ? "on" : ""}">${t}</span>`)
    .join('<span class="dot">·</span>');
  return `<div class="sidebar"><div class="tabs">${tabs}</div>${html}</div>`;
}

function windowHtml(f) {
  const title = f.title;
  const notice = f.notice ? `<div class="notice">${f.notice}</div>` : "";
  const sb = f.sidebar ? sidebar(f.sidebar) : "";
  return `<div class="window">
    <div class="titlebar"><div class="lights"><i></i><i></i><i></i></div>${title}</div>
    ${notice}
    <div class="body">${sb}<div class="page"><div class="column" style="${f.columnStyle || ""}">${rows(f.lines)}</div></div></div>
    ${f.picker ? picker(f.picker) : ""}
  </div>`;
}

function diskHtml(f) {
  const files = f.disk.map((file) => {
    const lines = file.lines.map((l) => {
      const mark = l[0];
      const kind = { "+": "add", "-": "del", "~": "meta", " ": "same", "=": "" }[mark] ?? "";
      const sign = mark === "+" || mark === "-" ? mark : "";
      return `<span class="ln ${kind}" data-m="${sign}">${esc(l.slice(1)) || " "}</span>`;
    }).join("");
    return `<div class="file"${file.wide ? ' style="grid-column:1 / -1"' : ""}><div class="path"><span>${esc(file.path)}</span><span class="tag">${esc(file.tag || "")}</span></div><pre>${lines}</pre></div>`;
  }).join("");
  return `<div class="disk"><h1>${f.heading}</h1><div class="files" style="grid-template-columns:${f.columns || "1fr 1fr"}">${files}</div></div>`;
}

function captionHtml(c) {
  if (!c) return "";
  return `<div class="caption"><span class="num">${c.n}</span><div class="text">${c.text}${c.keys ? `<div class="keys">${c.keys}</div>` : ""}</div></div>`;
}

function render() {
  const id = new URLSearchParams(location.search).get("f") || FRAMES[0].id;
  const f = FRAMES.find((x) => x.id === id);
  if (!f) { document.body.textContent = "No frame " + id; return; }
  document.title = id;
  document.body.innerHTML = (f.disk ? diskHtml(f) : windowHtml(f)) + captionHtml(f.caption);
}
