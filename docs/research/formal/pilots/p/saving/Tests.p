// Benchmark 2 test cases. `p check -tc <name>`.

test tcSaveCurrent [main=SaveCurrent]:
  assert AckedTextSurvives, WriteAhead in
  (union { Disk, Pile, OtherApp, PowerCut }, { SaveCurrent });

test tcSaveWal [main=SaveWal]:
  assert AckedTextSurvives, WriteAhead in
  (union { Disk, Pile, OtherApp, PowerCut }, { SaveWal });

test tcSaveAckEarly [main=SaveAckEarly]:
  assert AckedTextSurvives in
  (union { Disk, Pile, OtherApp, PowerCut }, { SaveAckEarly });

test tcSaveWeakDir [main=SaveWeakDir]:
  assert AckedTextSurvives, WriteAhead in
  (union { Disk, Pile, OtherApp, PowerCut }, { SaveWeakDir });

test tcSaveOtherApp [main=SaveOtherApp]:
  assert OtherWriteRecorded in
  (union { Disk, Pile, OtherApp, PowerCut }, { SaveOtherApp });
