# specs/save.qnt's checks, sourced by scripts/check-specs.sh (helpers documented there; what
# each shows: specs/README.md). Runs in specs/. Every model is finite (a program of at most 8
# steps, one power cut): TLC explores every state, so "no violation" is every run.

typecheck save.qnt

# G1, G2: saving a page.
must_pass "save G1 G2 saveBuilt AckedKept WriteAhead OldOrNew (TLC, every state)" 600 -- \
  verify save.qnt --main saveBuilt --backend tlc --invariants AckedKept WriteAhead OldOrNew
must_pass "save G1 G2 saveBuilt AckedKept WriteAhead OldOrNew (Apalache, 12 steps)" 900 -- \
  verify save.qnt --main saveBuilt --max-steps 12 --invariants AckedKept WriteAhead OldOrNew
must_fail "save saveBuilt NothingEverLost (not vacuous: an unacknowledged edit can be lost)" 600 -- \
  verify save.qnt --main saveBuilt --backend tlc --invariant NothingEverLost
must_pass "save G1 G2 saveNoDirSync (the folder flush isn't what keeps G1 and G2)" 600 -- \
  verify save.qnt --main saveNoDirSync --backend tlc --invariants AckedKept WriteAhead OldOrNew
must_fail "save G2 saveBeforeWriteAhead WriteAhead (the order before f8410dd)" 600 -- \
  verify save.qnt --main saveBeforeWriteAhead --backend tlc --invariant WriteAhead
must_fail "save G1 saveAckEarly AckedKept" 600 -- \
  verify save.qnt --main saveAckEarly --backend tlc --invariant AckedKept
must_fail "save saveNoTempSync OldOrNew" 600 -- \
  verify save.qnt --main saveNoTempSync --backend tlc --invariant OldOrNew

# G3, G5's ground: a new day's segment.
must_pass "save G3 G5 rollBuilt NoGap FlushedKept AckedKept (TLC, every state)" 600 -- \
  verify save.qnt --main rollBuilt --backend tlc --invariants NoGap FlushedKept AckedKept
must_fail "save G5 rollBeforeFix NoGap (the roll before this change)" 600 -- \
  verify save.qnt --main rollBeforeFix --backend tlc --invariant NoGap

# Traces for crates/pile-specs/tests/save.rs, from fixed seeds: the built designs' runs, the power
# cut at a step picked at the start (`initReplay`, `stepReplay`), and the older designs'
# counterexamples, replayed through the real code on the simulated disk.
traces save save-built 31 24 -- save.qnt --main saveBuilt --init initReplay --step stepReplay --max-steps 10 --max-samples 24
traces save roll-built 32 16 -- save.qnt --main rollBuilt --init initReplay --step stepReplay --max-steps 9 --max-samples 16
counterexample save save-before-write-ahead 33 -- save.qnt --main saveBeforeWriteAhead --max-steps 10 --max-samples 100000 --invariant WriteAhead
counterexample save roll-before-fix 34 -- save.qnt --main rollBeforeFix --max-steps 9 --max-samples 100000 --invariant NoGap
