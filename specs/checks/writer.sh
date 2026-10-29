# specs/writer.qnt's checks, sourced by scripts/check-specs.sh (helpers documented there; what
# each shows: specs/README.md). Runs in specs/. The same code runs with its real threads under
# Shuttle: crates/pile-core/tests/writer_shuttle.rs (scripts/check-shuttle.sh).

typecheck writer.qnt

# G1, G2 for the editor ↔ writer channel: what "Saved" says is on disk, a closed page's file
# holds everything typed, the open page's writer catches up once typing stops. The model is
# finite (MAX_EDITS, MAX_FAULTS), so TLC visits every state; Apalache's bounded run adds nothing
# (and took over 30 minutes for 12 steps).
must_pass "writer G1 writerBuilt invariants (TLC, every state)" 900 -- \
  verify writer.qnt --main writerBuilt --backend tlc --invariants NeverAhead SavedMeansHeld ClosedKeepsAll
must_pass "writer G1 writerBuilt CatchesUp (TLC, fairness)" 1800 -- \
  verify writer.qnt --main writerBuilt --backend tlc --temporal CatchesUp

# Not vacuous: faults, misplaced batches, resends and closes all happen; some run is fair.
must_fail "writer G1 writerBuilt NoFaults (not vacuous)" 600 -- \
  verify writer.qnt --main writerBuilt --backend tlc --invariant NoFaults
must_fail "writer G1 writerBuilt NeverMisplaced (not vacuous)" 600 -- \
  verify writer.qnt --main writerBuilt --backend tlc --invariant NeverMisplaced
must_fail "writer G1 writerBuilt NeverResent (not vacuous)" 600 -- \
  verify writer.qnt --main writerBuilt --backend tlc --invariant NeverResent
must_fail "writer G1 writerBuilt NeverClosed (not vacuous)" 600 -- \
  verify writer.qnt --main writerBuilt --backend tlc --invariant NeverClosed
must_fail "writer G1 writerBuilt FairnessNotVacuous (not vacuous)" 600 -- \
  verify writer.qnt --main writerBuilt --backend tlc --temporal FairnessNotVacuous

# Each bug the claims are there to catch (specs/writer.qnt's header).
must_fail "writer G1 writerNoResend CatchesUp (E5: a failed batch never resent)" 1800 -- \
  verify writer.qnt --main writerNoResend --backend tlc --temporal CatchesUp
must_fail "writer G1 writerGapDrops CatchesUp (E5: a version gap drops later edits)" 1800 -- \
  verify writer.qnt --main writerGapDrops --backend tlc --temporal CatchesUp
must_fail "writer G1 writerCountRejected SavedMeansHeld (E5: a rejected batch counted)" 600 -- \
  verify writer.qnt --main writerCountRejected --backend tlc --invariant SavedMeansHeld
must_fail "writer G1 writerStaleHeld SavedMeansHeld" 600 -- \
  verify writer.qnt --main writerStaleHeld --backend tlc --invariant SavedMeansHeld
must_fail "writer G1 writerCloseUnheard ClosedKeepsAll" 600 -- \
  verify writer.qnt --main writerCloseUnheard --backend tlc --invariant ClosedKeepsAll
must_fail "writer G1 writerHearPending SavedMeansHeld" 900 -- \
  verify writer.qnt --main writerHearPending --backend tlc --invariant SavedMeansHeld
must_fail "writer G1 writerResendOnce CatchesUp" 1800 -- \
  verify writer.qnt --main writerResendOnce --backend tlc --temporal CatchesUp
