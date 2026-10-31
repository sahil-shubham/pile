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

# Files: images and every other file in the pile (specs/sync_files.qnt). `scripts/check-specs.sh
# 'sync F'` runs these (and the Formats ones above), 'sync/files' their traces.
typecheck sync_files.qnt
# Safety, every claim: TLC over the Mac with the iPhone and over two Macs; the simulator over
# two Macs and the iPhone with two paths.
must_pass "sync Files G5 G8 syncFilesPhone Safety (TLC, every state)" 2400 -- \
  verify sync_files.qnt --main syncFilesPhone --backend tlc --invariant Safety
must_pass "sync Files G5 G8 syncFilesMacs Safety (TLC, every state)" 2400 -- \
  verify sync_files.qnt --main syncFilesMacs --backend tlc --invariant Safety
must_pass "sync Files G5 G8 syncFilesModel Safety (simulator, 4000 runs of 30 steps)" 1800 -- \
  run sync_files.qnt --main syncFilesModel --invariant Safety --max-samples 4000 --max-steps 30 --seed 201
# Temporal, under fairness: every version arrives; once writing stops, devices agree.
must_pass "sync Files G5 syncFilesPhone EveryVersionArrives (TLC, fairness)" 2400 -- \
  verify sync_files.qnt --main syncFilesPhone --backend tlc --temporal EveryVersionArrives
must_pass "sync Files G4 syncFilesPhone DeletesConverge (TLC, fairness)" 2400 -- \
  verify sync_files.qnt --main syncFilesPhone --backend tlc --temporal DeletesConverge
must_pass "sync Files G5 syncFilesMacs EveryVersionArrives (TLC, fairness)" 2400 -- \
  verify sync_files.qnt --main syncFilesMacs --backend tlc --temporal EveryVersionArrives
must_pass "sync Files G4 syncFilesMacs DeletesConverge (TLC, fairness)" 2400 -- \
  verify sync_files.qnt --main syncFilesMacs --backend tlc --temporal DeletesConverge
# The same claims at rest (no device's sync would change anything: every version there, the
# devices agreeing), on two Macs and the iPhone with two paths, by the simulator.
must_pass "sync Files G4 G5 syncFilesModel AtRest (simulator, 4000 runs of 30 steps)" 1800 -- \
  run sync_files.qnt --main syncFilesModel --invariant AtRest --max-samples 4000 --max-steps 30 --seed 205
# Not vacuous: a conflict copy is made, a delete lands, the iPhone lets a file go.
must_fail "sync Files syncFilesModel NoConflictCopy (a witness: a conflict copy is made)" 600 -- \
  run sync_files.qnt --main syncFilesModel --invariant NoConflictCopy --max-samples 20000 --max-steps 30 --seed 202
must_fail "sync Files syncFilesModel NoDeleteLands (a witness: a delete lands)" 600 -- \
  run sync_files.qnt --main syncFilesModel --invariant NoDeleteLands --max-samples 20000 --max-steps 30 --seed 203
must_fail "sync Files syncFilesModel NothingLetGo (a witness: the iPhone lets a file go)" 600 -- \
  run sync_files.qnt --main syncFilesModel --invariant NothingLetGo --max-samples 20000 --max-steps 30 --seed 204
# Older and buggy designs: each claim catches one.
must_fail "sync Files G5 syncFilesLastWriterWins EveryVersionArrives (no copy beside; TLC)" 2400 -- \
  verify sync_files.qnt --main syncFilesLastWriterWins --backend tlc --temporal EveryVersionArrives
must_fail "sync Files G5 syncFilesHeardOf EveryVersionArrives (v from what was heard of; TLC)" 2400 -- \
  verify sync_files.qnt --main syncFilesHeardOf --backend tlc --temporal EveryVersionArrives
must_fail "sync Files G5 syncFilesDeleteWins EveryVersionArrives (a delete beats an edit; TLC)" 2400 -- \
  verify sync_files.qnt --main syncFilesDeleteWins --backend tlc --temporal EveryVersionArrives
must_fail "sync Files G4 syncFilesOwnWins DeletesConverge (each keeps its own; TLC)" 2400 -- \
  verify sync_files.qnt --main syncFilesOwnWins --backend tlc --temporal DeletesConverge
must_fail "sync Files G8 syncFilesEvictIsDelete EvictionNeverDeletes (letting go taken for a delete; TLC)" 1200 -- \
  verify sync_files.qnt --main syncFilesEvictIsDelete --backend tlc --invariant EvictionNeverDeletes
must_fail "sync Files G5 syncFilesRecordBeforeParts NoBytesLost (the record before its parts; TLC)" 1200 -- \
  verify sync_files.qnt --main syncFilesRecordBeforeParts --backend tlc --invariant NoBytesLost

# Traces for crates/pile-specs (tests/sync_files.rs), from fixed seeds: random runs of the model
# as built; and each failing design's counterexample (at rest, for the temporal ones), which the
# real code is played through to show it doesn't fail the same way.
traces sync files 211 12 -- sync_files.qnt --main syncFilesModel --max-steps 30 --max-samples 12
# The witnesses' traces, the model as built: the real code follows each step by step.
counterexample sync files-conflict 212 -- sync_files.qnt --main syncFilesModel --invariant NoConflictCopy --max-samples 20000 --max-steps 30
counterexample sync files-let-go 213 -- sync_files.qnt --main syncFilesModel --invariant NothingLetGo --max-samples 20000 --max-steps 30
counterexample sync files-delete-lands 214 -- sync_files.qnt --main syncFilesModel --invariant NoDeleteLands --max-samples 20000 --max-steps 30
counterexample sync files-last-writer-wins 221 -- sync_files.qnt --main syncFilesLastWriterWins --invariant SettledDelivered --max-samples 200000 --max-steps 14
counterexample sync files-heard-of 222 -- sync_files.qnt --main syncFilesHeardOf --invariant SettledDelivered --max-samples 200000 --max-steps 14
counterexample sync files-delete-wins 223 -- sync_files.qnt --main syncFilesDeleteWins --invariant SettledDelivered --max-samples 200000 --max-steps 16
counterexample sync files-own-wins 224 -- sync_files.qnt --main syncFilesOwnWins --invariant SettledConverged --max-samples 200000 --max-steps 16
counterexample sync files-evict-is-delete 225 -- sync_files.qnt --main syncFilesEvictIsDelete --invariant EvictionNeverDeletes --max-samples 200000 --max-steps 14
counterexample sync files-record-before-parts 226 -- sync_files.qnt --main syncFilesRecordBeforeParts --invariant NoBytesLost --max-samples 200000 --max-steps 12
