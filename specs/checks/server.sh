# specs/server.qnt's checks, sourced by scripts/check-specs.sh (helpers documented there; what
# each shows: specs/README.md). Runs in specs/.

typecheck server.qnt

# S1: a removed device is never let in again.
must_pass "server S1 registryBuilt invariants (TLC, every state)" 600 -- \
  verify server.qnt --main registryBuilt --backend tlc --invariants RemovedStaysOut NoRemovedLetIn AckedIsStored LoadedIsInForce
must_pass "server S1 registryBuilt invariants (Apalache, 6 steps)" 1200 -- \
  verify server.qnt --main registryBuilt --max-steps 6 --invariants RemovedStaysOut NoRemovedLetIn AckedIsStored LoadedIsInForce
must_pass "server S1 registryBuilt IndInv (Apalache, any length)" 900 -- \
  verify server.qnt --main registryBuilt --inductive-invariant IndInv --invariants RemovedStaysOut NoRemovedLetIn AckedIsStored LoadedIsInForce
must_fail "server S1 registryBuilt BucketIsTruth (known gap)" 600 -- \
  verify server.qnt --main registryBuilt --backend tlc --invariant BucketIsTruth
must_fail "server S1 registryOld RemovedStaysOut" 600 -- \
  verify server.qnt --main registryOld --backend tlc --invariants RemovedStaysOut NoRemovedLetIn
must_fail "server S1 registryCopyLoad LoadedIsInForce" 600 -- \
  verify server.qnt --main registryCopyLoad --backend tlc --invariant LoadedIsInForce
must_fail "server S1 registryAckOnCopyFailure AckedIsStored" 600 -- \
  verify server.qnt --main registryAckOnCopyFailure --backend tlc --invariant AckedIsStored

# S2: an invite makes one device; a guesser gets MISSES tries.
must_pass "server S2 invitesBuilt invariants (TLC, every state)" 900 -- \
  verify server.qnt --main invitesBuilt --backend tlc --invariants OneDeviceJoins GuessesBounded
must_pass "server S2 invitesBuilt invariants (Apalache, 6 steps)" 1200 -- \
  verify server.qnt --main invitesBuilt --max-steps 6 --invariants OneDeviceJoins GuessesBounded
must_fail "server S2 invitesBuilt NobodyJoins (not vacuous)" 600 -- \
  verify server.qnt --main invitesBuilt --backend tlc --invariant NobodyJoins
must_fail "server S2 invitesBuilt NoStaleClaim (memory can lag the bucket)" 600 -- \
  verify server.qnt --main invitesBuilt --backend tlc --invariant NoStaleClaim
must_fail "server S2 invitesBlindClaim OneDeviceJoins" 900 -- \
  verify server.qnt --main invitesBlindClaim --backend tlc --invariant OneDeviceJoins
must_fail "server S2 invitesMissesInMemory GuessesBounded" 900 -- \
  verify server.qnt --main invitesMissesInMemory --backend tlc --invariant GuessesBounded

# S3: the server never holds the key, an invite's secret, or any text.
must_pass "server S3 confidentialityBuilt Confidential (TLC)" 600 -- \
  verify server.qnt --main confidentialityBuilt --backend tlc --invariant Confidential
must_pass "server S3 confidentialityBuilt Confidential (Apalache, 5 steps)" 1200 -- \
  verify server.qnt --main confidentialityBuilt --max-steps 5 --invariant Confidential
must_pass "server S3 confidentialityNoPsk Confidential (one lock holds)" 600 -- \
  verify server.qnt --main confidentialityNoPsk --backend tlc --invariant Confidential
must_pass "server S3 confidentialityNoConfirmCheck Confidential (one lock holds)" 600 -- \
  verify server.qnt --main confidentialityNoConfirmCheck --backend tlc --invariant Confidential
must_fail "server S3 confidentialityBuilt NoDeviceGetsKey (not vacuous)" 600 -- \
  verify server.qnt --main confidentialityBuilt --backend tlc --invariant NoDeviceGetsKey
must_fail "server S3 confidentialityNeither Confidential" 600 -- \
  verify server.qnt --main confidentialityNeither --backend tlc --invariant ServerNeverHoldsKey
must_fail "server S3 confidentialitySecretToServer Confidential" 600 -- \
  verify server.qnt --main confidentialitySecretToServer --backend tlc --invariant ServerNeverHoldsKey

# S4 (G5): every manifest in the bucket, written through the server or straight to the bucket,
# is eventually listed by every device that keeps listing.
must_pass "server S4 manifestsBuilt EveryChangeSeen (TLC, fairness)" 1800 -- \
  verify server.qnt --main manifestsBuilt --backend tlc --temporal EveryChangeSeen
must_pass "server S4 manifestsBuilt DoneChangesFinish (TLC, fairness)" 1800 -- \
  verify server.qnt --main manifestsBuilt --backend tlc --temporal DoneChangesFinish
must_pass "server S4 manifestsBuilt NotStuck (TLC, every state)" 900 -- \
  verify server.qnt --main manifestsBuilt --backend tlc --invariant NotStuck
must_pass "server S4 manifestsBuilt NotStuck (Apalache, 6 steps)" 1200 -- \
  verify server.qnt --main manifestsBuilt --max-steps 6 --invariant NotStuck
must_pass "server S4 manifestsBuiltTwoReaders NotStuck (Apalache, 10 steps)" 1800 -- \
  verify server.qnt --main manifestsBuiltTwoReaders --max-steps 10 --invariant NotStuck
must_pass "server S4 manifestsBuiltTwoReaders NotStuck (simulator, 100,000 runs of 40 steps)" 1800 -- \
  run server.qnt --main manifestsBuiltTwoReaders --max-steps 40 --max-samples 100000 --seed 32 --invariant NotStuck
must_fail "server S4 manifestsBuilt FairnessNotVacuous (not vacuous)" 900 -- \
  verify server.qnt --main manifestsBuilt --backend tlc --temporal FairnessNotVacuous
must_fail "server S4 manifestsNoLook EveryChangeSeen" 1800 -- \
  verify server.qnt --main manifestsNoLook --backend tlc --temporal EveryChangeSeen
must_fail "server S4 manifestsListingTeaches EveryChangeSeen" 1800 -- \
  verify server.qnt --main manifestsListingTeaches --backend tlc --temporal EveryChangeSeen
must_fail "server S4 manifestsBeforeFix EveryChangeSeen" 1800 -- \
  verify server.qnt --main manifestsBeforeFix --backend tlc --temporal EveryChangeSeen
must_fail "server S4 manifestsGraceOnTime EveryChangeSeen" 1800 -- \
  verify server.qnt --main manifestsGraceOnTime --backend tlc --temporal EveryChangeSeen
must_fail "server S4 manifestsLoadFinishes EveryChangeSeen" 1800 -- \
  verify server.qnt --main manifestsLoadFinishes --backend tlc --temporal EveryChangeSeen
must_fail "server S4 manifestsOld EveryChangeSeen" 1800 -- \
  verify server.qnt --main manifestsOld --backend tlc --temporal EveryChangeSeen

# S5: a slow upload by an active device eventually lands; a request sent again changes nothing.
must_pass "server S5 uploadsBuilt Safety (TLC, every state)" 900 -- \
  verify server.qnt --main uploadsBuilt --backend tlc --invariant Safety
must_pass "server S5 uploadsBuilt Safety (Apalache, 8 steps)" 1200 -- \
  verify server.qnt --main uploadsBuilt --max-steps 8 --invariant Safety
must_pass "server S5 uploadsBuilt SlowUploadLands (TLC, fairness)" 1800 -- \
  verify server.qnt --main uploadsBuilt --backend tlc --temporal SlowUploadLands
must_fail "server S5 uploadsBuilt NoChunkReplayed (not vacuous)" 600 -- \
  verify server.qnt --main uploadsBuilt --backend tlc --invariant NoChunkReplayed
must_fail "server S5 uploadsBuilt NeverDeleted (not vacuous)" 600 -- \
  verify server.qnt --main uploadsBuilt --backend tlc --invariant NeverDeleted
must_fail "server S5 uploadsOld SlowUploadLands" 1800 -- \
  verify server.qnt --main uploadsOld --backend tlc --temporal SlowUploadLands
must_pass "server S5 uploadsOld DeletableTakenOnce DeletedStaysDeleted (the old design was safe)" 900 -- \
  verify server.qnt --main uploadsOld --backend tlc --invariants DeletableTakenOnce DeletedStaysDeleted RemovedRefused
must_fail "server S5 uploadsStrictWriteOnce SlowUploadLands" 1800 -- \
  verify server.qnt --main uploadsStrictWriteOnce --backend tlc --temporal SlowUploadLands
must_fail "server S5 uploadsWakeFloor FreshNeverRefused" 900 -- \
  verify server.qnt --main uploadsWakeFloor --backend tlc --invariant FreshNeverRefused
must_fail "server S5 uploadsLargeGrace DeletedStaysDeleted" 900 -- \
  verify server.qnt --main uploadsLargeGrace --backend tlc --invariant DeletedStaysDeleted
must_fail "server S5 uploadsRelaxDeletable DeletedStaysDeleted" 900 -- \
  verify server.qnt --main uploadsRelaxDeletable --backend tlc --invariant DeletedStaysDeleted

# S6: a share exposes nothing outside its public files; a share taken down is never served again.
must_pass "server S6 sharesBuilt Shares (TLC, every state)" 600 -- \
  verify server.qnt --main sharesBuilt --backend tlc --invariant Shares
must_pass "server S6 sharesBuilt Shares (Apalache, 8 steps)" 1200 -- \
  verify server.qnt --main sharesBuilt --max-steps 8 --invariant Shares
must_fail "server S6 sharesBuilt NothingServed (not vacuous)" 600 -- \
  verify server.qnt --main sharesBuilt --backend tlc --invariant NothingServed
must_fail "server S6 sharesNoTombstone GoneNeverServed" 600 -- \
  verify server.qnt --main sharesNoTombstone --backend tlc --invariant GoneNeverServed
must_fail "server S6 sharesServeAny SharesOnlyPublic" 600 -- \
  verify server.qnt --main sharesServeAny --backend tlc --invariant SharesOnlyPublic

# S7: one writer's devices: never two active under one prefix; an active device can publish.
must_pass "server S7 prefixesBuilt NeverTwoActive (TLC, every state)" 600 -- \
  verify server.qnt --main prefixesBuilt --backend tlc --invariant NeverTwoActive
must_pass "server S7 prefixesBuilt ActiveCanPublish (TLC, fairness)" 900 -- \
  verify server.qnt --main prefixesBuilt --backend tlc --temporal ActiveCanPublish
must_fail "server S7 prefixesNoReplace ActiveCanPublish" 900 -- \
  verify server.qnt --main prefixesNoReplace --backend tlc --temporal ActiveCanPublish
must_fail "server S7 prefixesRemovedKeeps ActiveCanPublish" 900 -- \
  verify server.qnt --main prefixesRemovedKeeps --backend tlc --temporal ActiveCanPublish
must_fail "server S7 prefixesNoHeldCheck NeverTwoActive" 600 -- \
  verify server.qnt --main prefixesNoHeldCheck --backend tlc --invariant NeverTwoActive

# Traces for crates/pile-specs (tests/server_*.rs), from fixed seeds.
traces server registry-built 11 40 -- server.qnt --main registryBuilt --max-steps 30 --max-samples 40
traces server invites-built 12 40 -- server.qnt --main invitesBuilt --max-steps 30 --max-samples 40
traces server confidentiality-built 13 16 -- server.qnt --main confidentialityBuilt --max-steps 8 --max-samples 16
traces server manifests-built 14 40 -- server.qnt --main manifestsBuilt --step stepReplay --max-steps 40 --max-samples 40
traces server uploads-built 15 40 -- server.qnt --main uploadsBuilt --step stepReplay --max-steps 30 --max-samples 40
traces server shares-built 16 40 -- server.qnt --main sharesBuilt --step stepReplay --max-steps 30 --max-samples 40
counterexample server registry-old 21 -- server.qnt --main registryOld --max-steps 12 --max-samples 100000 --invariant NoRemovedLetIn
counterexample server registry-built-late 22 -- server.qnt --main registryBuilt --max-steps 12 --max-samples 100000 --invariant BucketIsTruth
counterexample server invites-blind-claim 23 -- server.qnt --main invitesBlindClaim --max-steps 16 --max-samples 1000000 --invariant OneDeviceJoins
counterexample server invites-stale-claim 26 -- server.qnt --main invitesBuilt --max-steps 16 --max-samples 1000000 --invariant NoStaleClaim
counterexample server confidentiality-neither 24 -- server.qnt --main confidentialityNeither --max-steps 8 --max-samples 100000 --invariant ServerNeverHoldsKey
counterexample server manifests-before-fix 25 -- server.qnt --main manifestsBeforeFix --step stepReplay --max-steps 20 --max-samples 100000 --invariant NotStuck
counterexample server manifests-no-look 30 -- server.qnt --main manifestsNoLook --step stepReplay --max-steps 20 --max-samples 100000 --invariant NotStuck
counterexample server manifests-listing-teaches 31 -- server.qnt --main manifestsListingTeaches --step stepReplay --max-steps 20 --max-samples 1000000 --invariant NotStuck
counterexample server uploads-wake-floor 27 -- server.qnt --main uploadsWakeFloor --max-steps 20 --max-samples 1000000 --invariant FreshNeverRefused
counterexample server uploads-large-grace 28 -- server.qnt --main uploadsLargeGrace --max-steps 16 --max-samples 1000000 --invariant DeletedStaysDeleted
traces server prefixes-built 33 40 -- server.qnt --main prefixesBuilt --max-steps 20 --max-samples 40
counterexample server shares-no-tombstone 29 -- server.qnt --main sharesNoTombstone --max-steps 12 --max-samples 100000 --invariant GoneNeverServed
