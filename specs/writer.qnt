// The editor ↔ writer channel (G1, G2): what pile's page (`crates/pile/src/pad.rs`) sends to its
// writer thread through pile-core's `Outbox` (`crates/pile-core/src/writer/outbox.rs`), what the
// writer does with it (`run`, `Updates` in `crates/pile-core/src/writer.rs`; `Doc::apply`,
// `replace`, `save_unless_changed`, `close` in `doc.rs`), and what comes back (`Event`).
//
// This is the protocol, not the threads: the same code runs with its real threads under Shuttle
// in `crates/pile-core/tests/writer_shuttle.rs`. Versions stand for texts: the editor's text after
// its nth change is version n; the page holding -1 means a text the editor never had (a batch
// made on top of one the page lacks that happened to fit somewhere else).
//
// Disk faults: up to MAX_FAULTS writes are refused, each either before the change reaches the
// page (`Doc::apply`'s catch-up of an earlier change failed again: the page lacks the batch) or
// after (the log write failed: the page has it, recorded by the next catch-up). The disk works
// once the page is closing: G1's assumption that the disk takes writes. Nothing more is assumed
// of the writer: a batch that doesn't fit the page is refused, or fits where it shouldn't.
//
// VARIANT picks the code: "built" is pile as it is; each other one is a bug, kept so the claims
// below are known to catch it (scripts/check-specs.sh runs them and expects each to fail):
//   noResend      the pad ignores `Event::Failed` (E5 review: a failed batch never resent)
//   gapDrops      the pad takes a change only if its version is the last one's plus one
//                 (E5 review: a version gap drops every later edit)
//   countRejected the writer counts a refused batch as held (E5 review: a rejected batch
//                 counted as saved)
//   staleHeld     the writer counts a batch that fit after a failed one as held
//   closeUnheard  close sends the whole text only after a failure it has heard of: a failure
//                 still on its way when the page closes is never settled (found by this spec;
//                 fixed in `Outbox::close`)
//   hearPending   the pad takes an event with a batch still unsent (`Pad::wait_for_disk` did):
//                 after a failure the whole text goes, a save clears the resend, and the batch
//                 then goes as changes to a text the writer already has (found by this spec;
//                 fixed in `Pad::take_disk_events`)
//   resendOnce    after a failure the whole text goes once: if it fails too, nothing more goes
//                 until the next keystroke, and a crash meanwhile loses the typing (found by this
//                 spec; fixed in `Outbox::heard`, by `Event::Failed`'s count of updates)
module writer {
  const VARIANT: str

  pure val MAX_EDITS = 3
  pure val MAX_FAULTS = 2

  // To the writer: "apply" (the editor's changes from version `base`), "replace" (the whole
  // text), "save".
  type Cmd = { kind: str, base: int, to: int }
  // To the pad: "saved" (`Event::Saved { updates }`, and the version the file then holds) or
  // "failed".
  type Ev = { kind: str, updates: int, file: int }

  // The editor.
  var edits: int            // its text's version
  var ver: int              // its own numbering of changes (`EditorEvent::Changed::version`)
  // The pad and its outbox.
  var taken: int            // the text version the changes taken in reach
  var seen: int             // the editor's numbering as of the last change taken in
  var flushed: int          // the version the batches sent so far reach
  var sent: int             // updates sent
  var sentTo: int -> int    // the version each update carried the writer to
  var saveRequested: int
  var resend: bool
  var wholeSent: int        // the update the whole text last went as (0: never)
  var closing: bool
  // The channel.
  var toWriter: List[Cmd]
  var toPad: List[Ev]
  // The writer thread and its document.
  var page: int
  var file: int
  var received: int
  var held: int
  var stale: bool
  var faults: int
  var closed: bool

  action init = all {
    edits' = 0, ver' = 0,
    taken' = 0, seen' = 0, flushed' = 0, sent' = 0, sentTo' = Map(0 -> 0), saveRequested' = 0,
    resend' = false, wholeSent' = 0, closing' = false,
    toWriter' = [], toPad' = [],
    page' = 0, file' = 0, received' = 0, held' = 0, stale' = false, faults' = 0, closed' = false,
  }

  // What a batch sends (`Outbox::send`): the changes since the last one, or after a failure the
  // editor's whole text, which is at `edits` even when some changes weren't taken in.
  def batch(upTo: int): Cmd =
    if (resend) { kind: "replace", base: -1, to: edits } else { kind: "apply", base: flushed, to: upTo }

  // A change in the editor, taken in by the pad as it happens (`Pad::changed`, `Outbox::take`).
  // The editor's numbering may skip.
  action keystroke = all {
    not(closing),
    edits < MAX_EDITS,
    nondet jump = Set(1, 2).oneOf()
    val v = ver + jump
    // Built: a change to the text the pad last took in is this document's, whatever its number.
    val take = if (VARIANT == "gapDrops") v == seen + 1 else true
    all {
      edits' = edits + 1,
      ver' = v,
      taken' = if (take) edits + 1 else taken,
      seen' = if (take) v else seen,
    },
    flushed' = flushed, sent' = sent, sentTo' = sentTo, saveRequested' = saveRequested,
    resend' = resend, wholeSent' = wholeSent, closing' = closing, toWriter' = toWriter, toPad' = toPad,
    page' = page, file' = file, received' = received, held' = held, stale' = stale,
    faults' = faults, closed' = closed,
  }

  // The pad's tick sends the batch (`Pad::flush`).
  action flush = all {
    not(closing),
    taken > flushed,
    val m = batch(taken)
    all {
      toWriter' = toWriter.append(m),
      sentTo' = sentTo.put(sent + 1, m.to),
      wholeSent' = if (m.kind == "replace") sent + 1 else wholeSent,
    },
    flushed' = taken,
    sent' = sent + 1,
    edits' = edits, ver' = ver, taken' = taken, seen' = seen, saveRequested' = saveRequested,
    resend' = resend, closing' = closing, toPad' = toPad,
    page' = page, file' = file, received' = received, held' = held, stale' = stale,
    faults' = faults, closed' = closed,
  }

  // A pause in typing: the pad asks for a save (`Outbox::save`).
  action requestSave = all {
    not(closing),
    sent > saveRequested,
    toWriter' = toWriter.append({ kind: "save", base: -1, to: -1 }),
    saveRequested' = sent,
    edits' = edits, ver' = ver, taken' = taken, seen' = seen, flushed' = flushed, sent' = sent,
    sentTo' = sentTo, resend' = resend, wholeSent' = wholeSent, closing' = closing, toPad' = toPad,
    page' = page, file' = file, received' = received, held' = held, stale' = stale,
    faults' = faults, closed' = closed,
  }

  // The update the whole text last went as, after `ms` go too.
  def wholeAfter(ms: List[Cmd]): int =
    ms.indices().fold(wholeSent, (acc, i) => if (ms[i].kind == "replace") sent + i + 1 else acc)

  // The versions sent updates carry, after `ms` go too.
  def carrying(ms: List[Cmd]): int -> int =
    ms.indices().fold(sentTo, (acc, i) => acc.put(sent + i + 1, ms[i].to))

  // The pad takes the writer's next event (`Pad::take_disk_events`, `Outbox::heard`); once
  // closing it takes none. The batch goes first, so the whole text sent for a failure holds
  // every change sent before it (hearPending: the batch stays, and goes later as changes to a
  // text the writer no longer has).
  action hear = all {
    not(closing),
    toPad.length() > 0,
    val first = if (taken > flushed and VARIANT != "hearPending") [batch(taken)] else []
    val e = toPad.head()
    // After a failure the whole text goes at once, unless one sent after the failure is on its
    // way (the failure came from an update before it). resendOnce: unless the pad is resending
    // already, which leaves a failed whole text unsent until the next keystroke.
    val again = e.kind == "failed" and VARIANT != "noResend" and
      (if (VARIANT == "resendOnce") not(resend) else e.updates >= wholeAfter(first))
    val ms = first.concat(if (again) [{ kind: "replace", base: -1, to: edits }] else [])
    all {
      resend' = if (e.kind == "failed" and VARIANT != "noResend") true
                else if (e.kind == "saved" and e.updates == sent + first.length()) false
                else resend,
      toWriter' = toWriter.concat(ms),
      sent' = sent + ms.length(),
      sentTo' = carrying(ms),
      wholeSent' = wholeAfter(ms),
      flushed' = if (first.length() > 0) taken else flushed,
    },
    toPad' = toPad.tail(),
    edits' = edits, ver' = ver, taken' = taken, seen' = seen,
    saveRequested' = saveRequested, closing' = closing,
    page' = page, file' = file, received' = received, held' = held, stale' = stale,
    faults' = faults, closed' = closed,
  }

  // The page closes (`Pad::close_doc`): the batch goes, then the whole text (`Outbox::close`),
  // then `Writer::close`. Typing and events stop here.
  action close = all {
    not(closing),
    val first = if (taken > flushed) [batch(taken)] else []
    // Built: the whole text always (the writer records only what the page lacks of it), so a
    // failure still on its way back is settled too. closeUnheard: only after a failure the pad
    // has heard of.
    val settle = if (VARIANT == "closeUnheard") resend else true
    val second = if (settle) [{ kind: "replace", base: -1, to: edits }] else []
    val ms = first.concat(second)
    all {
      toWriter' = toWriter.concat(ms),
      sent' = sent + ms.length(),
      sentTo' = carrying(ms),
      wholeSent' = wholeAfter(ms),
      flushed' = if (taken > flushed) taken else flushed,
    },
    closing' = true,
    edits' = edits, ver' = ver, taken' = taken, seen' = seen, saveRequested' = saveRequested,
    resend' = resend, toPad' = toPad,
    page' = page, file' = file, received' = received, held' = held, stale' = stale,
    faults' = faults, closed' = closed,
  }

  // The writer thread carries out the next command. `outcome`: "ok", or a refused write
  // ("faultBefore", "faultAfter"); `wrongFit`: a batch the page lacks the base of fits anyway.
  action carryOut(outcome: str, wrongFit: bool): bool = all {
    toWriter.length() > 0,
    outcome == "ok" or (faults < MAX_FAULTS and not(closing)),
    val m = toWriter.head()
    val fault = outcome != "ok"
    if (m.kind == "save") all {
      // `Doc::save_unless_changed`: the file gets what the page holds.
      file' = if (fault) file else page,
      toPad' = toPad.append(
        if (fault) { kind: "failed", updates: received, file: -1 }
        else { kind: "saved", updates: held, file: page }),
      page' = page, received' = received, held' = held, stale' = stale,
    } else {
      val fits = m.kind == "replace" or m.base == page
      // Whether the change reaches the page, and to what.
      val lands = fits or wrongFit
      val landed = if (fits) m.to else -1
      val changed = if (outcome == "faultBefore") false else lands
      // `Updates::changed`: whether `Doc` returned Ok.
      val ok = outcome == "ok" and lands
      val whole = m.kind == "replace"
      val counts =
        if (ok) whole or not(stale) or VARIANT == "staleHeld"
        else VARIANT == "countRejected"
      all {
        page' = if (changed) landed else page,
        received' = received + 1,
        held' = if (counts) received + 1 else held,
        stale' = if (ok) (stale and not(whole)) else true,
        toPad' = if (ok) toPad
                 else toPad.append({ kind: "failed", updates: received + 1, file: -1 }),
        file' = file,
      }
    },
    toWriter' = toWriter.tail(),
    faults' = if (outcome != "ok") faults + 1 else faults,
    edits' = edits, ver' = ver, taken' = taken, seen' = seen, flushed' = flushed, sent' = sent,
    sentTo' = sentTo, saveRequested' = saveRequested, resend' = resend, wholeSent' = wholeSent,
    closing' = closing,
    closed' = closed,
  }

  // Everything sent has been carried out: the writer saves what the page holds, records the close
  // and stops (`run`'s end, `Doc::close`).
  action shutDown = all {
    closing,
    not(closed),
    toWriter.length() == 0,
    file' = page,
    closed' = true,
    edits' = edits, ver' = ver, taken' = taken, seen' = seen, flushed' = flushed, sent' = sent,
    sentTo' = sentTo, saveRequested' = saveRequested, resend' = resend, wholeSent' = wholeSent,
    closing' = closing,
    toWriter' = toWriter, toPad' = toPad,
    page' = page, received' = received, held' = held, stale' = stale, faults' = faults,
  }

  action step = any {
    keystroke,
    flush,
    requestSave,
    hear,
    close,
    nondet outcome = Set("ok", "faultBefore", "faultAfter").oneOf()
    nondet wrongFit = Set(true, false).oneOf()
    carryOut(outcome, wrongFit),
    shutDown,
  }

  val vars = (edits, ver, taken, seen, flushed, sent, sentTo, saveRequested, resend, wholeSent,
              closing, toWriter, toPad, page, file, received, held, stale, faults, closed)

  // The writer never holds a text the editor hasn't reached.
  val NeverAhead: bool = page <= edits

  // G1, G2 as the page shows them: whenever the pad could take a save that holds every update
  // sent (it shows "Saved" and stops resending), the file holds the text the last one carried.
  val SavedMeansHeld: bool = toPad.indices().forall(i => {
    val e = toPad[i]
    (e.kind == "saved" and e.updates == sent) implies e.file == sentTo.get(sent)
  })

  // G1 on closing: once the writer has stopped, the file holds everything typed.
  val ClosedKeepsAll: bool = closed implies file == edits

  // G1 for the open page: once typing stops and the pad goes on flushing and listening, the
  // writer ends up holding everything typed (the pilot's `CatchesUp`).
  temporal fairness = and {
    weakFair(flush, vars),
    weakFair(hear, vars),
    weakFair(carryOut("ok", false), vars),
  }
  temporal CatchesUp = fairness implies eventually(always(closing or page == edits))

  // Witnesses that the runs above reach what they're there for: each must fail.
  val NoFaults: bool = faults == 0                    // a write is refused
  val NeverMisplaced: bool = page >= 0                // a batch fits where it shouldn't
  val NeverResent: bool = closing or wholeSent == 0   // a whole text goes for a failure
  val NeverClosed: bool = not(closed)                 // the page closes
  temporal FairnessNotVacuous = not(fairness)         // some run is fair
}

module writerBuilt { import writer(VARIANT = "built").* }
module writerNoResend { import writer(VARIANT = "noResend").* }
module writerGapDrops { import writer(VARIANT = "gapDrops").* }
module writerCountRejected { import writer(VARIANT = "countRejected").* }
module writerStaleHeld { import writer(VARIANT = "staleHeld").* }
module writerCloseUnheard { import writer(VARIANT = "closeUnheard").* }
module writerHearPending { import writer(VARIANT = "hearPending").* }
module writerResendOnce { import writer(VARIANT = "resendOnce").* }
