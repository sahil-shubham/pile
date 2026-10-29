// Benchmark 1 test cases. `p check -tc <name>`.

test tcOldRegistryCopyFails [main=OldRegistryCopyFails]:
  assert RemovedStaysOut in
  (union { NoteBucket, ObjectStorage, RegistryObject, Remover, Knocker, Resetter }, { OldRegistryCopyFails });

test tcOldRegistryReset [main=OldRegistryReset]:
  assert RemovedStaysOut in
  (union { NoteBucket, ObjectStorage, RegistryObject, Remover, Knocker, Resetter }, { OldRegistryReset });

test tcFixedRegistry [main=FixedRegistry]:
  assert RemovedStaysOut in
  (union { NoteBucket, ObjectStorage, RegistryObject, Remover, Knocker, Resetter }, { FixedRegistry });

test tcOldManifests [main=OldManifests]:
  assert EveryManifestIsSeen in
  (union { ManifestBucket, Control, PutRequest, Pusher, Poller }, { OldManifests });

test tcFixedManifests [main=FixedManifests]:
  assert EveryManifestIsSeen in
  (union { ManifestBucket, Control, PutRequest, Pusher, Poller }, { FixedManifests });
