# specs/sync.qnt's checks, sourced by scripts/check-specs.sh (helpers documented there; what
# each shows: specs/README.md). Runs in specs/.

typecheck sync.qnt

# Safety, every claim (G5 G8, formats): TLC over the whole small model; the simulator over the
# big one (two pages, three faults, a copy) and the one with chunks not locked.
must_pass "sync G5 G8 syncSmall Safety (TLC, every state)" 2400 -- \
  verify sync.qnt --main syncSmall --backend tlc --invariant Safety
must_pass "sync G5 G8 syncModel Safety (simulator, 4000 runs of 30 steps)" 1800 -- \
  run sync.qnt --main syncModel --invariant Safety --max-samples 4000 --max-steps 30 --seed 101
must_pass "sync G5 G8 syncReplay Safety (simulator, 4000 runs of 30 steps)" 1800 -- \
  run sync.qnt --main syncReplay --step stepReplay --invariant Safety --max-samples 4000 --max-steps 30 --seed 102
# Outside G8's assumptions (chunks unlocked and rolled back): a copy's history mixes with the
# device's. Expected to fail; it's why chunks must stay locked.
must_fail "sync G8 syncUnlocked OneHistoryPerWriter (chunks rolled back: outside the assumptions)" 1800 -- \
  run sync.qnt --main syncUnlocked --invariant OneHistoryPerWriter --max-samples 20000 --max-steps 30 --seed 103

# Formats: a delta on a base in a newer format (before the fix) leaves the older build stuck.
must_pass "sync Formats syncFormat FormatRule OlderBuildNotStuck (simulator)" 900 -- \
  run sync.qnt --main syncFormat --step stepDelta --invariant "FormatRule and OlderBuildNotStuck" --max-samples 20000 --max-steps 16 --seed 104
must_fail "sync Formats syncSmallBeforeFix FormatRule (TLC)" 1200 -- \
  verify sync.qnt --main syncSmallBeforeFix --backend tlc --invariant FormatRule
must_fail "sync Formats syncFormatBeforeFix OlderBuildNotStuck (simulator)" 900 -- \
  run sync.qnt --main syncFormatBeforeFix --step stepDelta --invariant OlderBuildNotStuck --max-samples 50000 --max-steps 14 --seed 5

# G4, G5 (temporal): devices that keep syncing get every edit and converge, under fairness.
must_pass "sync G5 syncSmall EveryEditArrives (TLC, fairness)" 2400 -- \
  verify sync.qnt --main syncSmall --backend tlc --temporal EveryEditArrives
must_pass "sync G4 syncSmall EveryoneConverges (TLC, fairness)" 2400 -- \
  verify sync.qnt --main syncSmall --backend tlc --temporal EveryoneConverges
# Before a push checked its newest manifest (a written-over delta's writing never arrived).
must_fail "sync G5 syncSmallNewestUnchecked EveryEditArrives (TLC, fairness)" 2400 -- \
  verify sync.qnt --main syncSmallNewestUnchecked --backend tlc --temporal EveryEditArrives

# Seeded bugs: each claim catches its bug.
must_fail "sync G8 syncOlderManifest SeenNeverGoesBack (taking an older manifest)" 1200 -- \
  verify sync.qnt --main syncOlderManifest --backend tlc --invariant SeenNeverGoesBack
must_fail "sync G8 syncPublishBeforeCheck OneHistoryPerWriter (no own-history check)" 1200 -- \
  verify sync.qnt --main syncPublishBeforeCheck --backend tlc --invariant OneHistoryPerWriter
must_fail "sync G5 syncNoReadBack PushOkMeansPublished (a taken chunk not read back; simulator)" 600 -- \
  run sync.qnt --main syncNoReadBack --invariant PushOkMeansPublished --max-samples 100000 --max-steps 16 --seed 107
must_fail "sync G8 syncUnsealed Confidential (manifests in plaintext)" 900 -- \
  verify sync.qnt --main syncUnsealed --backend tlc --invariant Confidential
must_fail "sync Formats syncFormatIgnoresSeen FormatRule (newest format whatever is seen)" 900 -- \
  verify sync.qnt --main syncFormatIgnoresSeen --backend tlc --invariant FormatRule

# Traces for crates/pile-specs (tests/sync.rs), from fixed seeds.
traces sync sync-replay 31 12 -- sync.qnt --main syncReplay --step stepReplay --max-steps 30 --max-samples 12
traces sync sync-format 32 12 -- sync.qnt --main syncFormat --step stepDelta --max-steps 20 --max-samples 12
# A witness, not a claim: B takes A's deltas after A came down to B's format (replayed with A
# padded so the real code sends deltas too).
counterexample sync sync-format-delta 105 -- sync.qnt --main syncFormat --step stepDelta --max-steps 20 --max-samples 200000 --invariant NoDeltaTakenByOlderBuild
