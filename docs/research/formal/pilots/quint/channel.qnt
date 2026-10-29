// Area B probe: the editor ↔ writer channel as a protocol (not the threads).
//
// The pad (crates/pile/src/pad.rs) sends the editor's changes as batches (`Writer::apply`,
// pad.rs:1735-1772); the writer thread applies each to the page and log, or answers
// `Event::Failed` when one doesn't fit the page or the disk refuses (writer.rs:172-176, 255-262);
// on Failed the pad sends the whole text instead (`resend`, `Writer::replace`, pad.rs:1328-1338)
// until a Saved covering it comes back (pad.rs:1315-1317).
//
// VARIANT = "built": as above. VARIANT = "noResend": the E5 review's bug, a failed batch never
// resent: every later batch is made on top of text the writer doesn't have.
module channel {
  const VARIANT: str

  pure val MAX_EDITS = 3
  pure val MAX_FAULTS = 1

  type Msg = { kind: str, base: int, to: int }   // "apply" (changes from `base`) | "replace"
  type Ev = { ok: bool, to: int }

  var edits: int          // the editor's version
  var sent: int           // the version the pad last sent up to
  var resend: bool
  var toWriter: List[Msg]
  var toPad: List[Ev]
  var page: int           // the version the writer's page and log hold
  var faults: int

  action init = all {
    edits' = 0, sent' = 0, resend' = false, toWriter' = [], toPad' = [], page' = 0, faults' = 0,
  }

  action keystroke = all {
    edits < MAX_EDITS,
    edits' = edits + 1,
    sent' = sent, resend' = resend, toWriter' = toWriter, toPad' = toPad, page' = page, faults' = faults,
  }

  // The pad's flush: the batch since the last one, or the whole text after a failure.
  action flush = all {
    sent < edits,
    toWriter' = toWriter.append(
      if (resend) { kind: "replace", base: -1, to: edits } else { kind: "apply", base: sent, to: edits }),
    sent' = edits,
    edits' = edits, resend' = resend, toPad' = toPad, page' = page, faults' = faults,
  }

  // The writer thread takes the next command. `diskOk`: the write worked (a fault is bounded).
  action writer(diskOk: bool): bool = all {
    toWriter.length() > 0,
    diskOk or faults < MAX_FAULTS,
    val m = toWriter.head()
    val fits = m.kind == "replace" or m.base == page
    val ok = fits and diskOk
    all {
      page' = if (ok) m.to else page,
      toPad' = toPad.append({ ok: ok, to: m.to }),
    },
    toWriter' = toWriter.tail(),
    faults' = if (diskOk) faults else faults + 1,
    edits' = edits, sent' = sent, resend' = resend,
  }

  // The pad takes the writer's event.
  action pad = all {
    toPad.length() > 0,
    val e = toPad.head()
    val again = not(e.ok) and not(resend) and VARIANT == "built"
    all {
      resend' = if (again) true else if (e.ok and e.to == sent) false else resend,
      toWriter' = if (again) toWriter.append({ kind: "replace", base: -1, to: edits }) else toWriter,
      sent' = if (again) edits else sent,
    },
    toPad' = toPad.tail(),
    edits' = edits, page' = page, faults' = faults,
  }

  action step = any {
    keystroke,
    flush,
    nondet diskOk = Set(true, false).oneOf()
    writer(diskOk),
    pad,
  }

  val vars = (edits, sent, resend, toWriter, toPad, page, faults)

  // Typing stops (edits are bounded); the pad keeps flushing, the writer keeps working, events
  // keep arriving.
  temporal fairness = and {
    weakFair(flush, vars),
    weakFair(writer(true), vars),
    weakFair(pad, vars),
  }

  // G1 for the channel: once typing stops, the writer ends up holding everything typed.
  temporal CatchesUp = fairness implies eventually(always(page == edits))

  // The writer never holds a version the editor hasn't reached.
  val NeverAhead: bool = page <= edits
}

module channelBuilt { import channel(VARIANT = "built").* }
module channelNoResend { import channel(VARIANT = "noResend").* }
