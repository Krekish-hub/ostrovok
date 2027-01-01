# Dock API timing (diagnostic candidate)

The existing frame groups and historical fields are unchanged. In production, the old `видеокарта` group is elapsed wall-clock time around Direct2D `EndDraw`, not GPU utilization, GPU execution time, or a queue measurement. It may include library/driver blocking, implicit synchronization, or descheduling. Its internal components cannot be separated by these timestamps. No lock is moved or added.

For a consecutive, non-hushed Dock frame exceeding 50 ms, the existing worst-frame summary can append three values measured on the same frame. The existing >150 ms, once-per-minute jerk line can append the same suffix:

```
, API wall ms: EndDraw 180.0, Present lock 6.0, Present call 4.0
```

These example values are illustrative synthetic values only. `Present lock` measures wall time around the already-existing explicit D2D lock acquisition (including small wrapper/clock costs); `Present call` measures the existing Present path under that lock, including its trivial interval selection. These durations can distinguish which API *path* consumed time, not the owner or cause of a D2D internal lock stall, driver stall, scheduler stall, or GPU activity. Driver and compositor diagnosis requires a separate controlled trace when a reproducible case is available. The old `показ` total also includes guard release and bookkeeping, so the two new sub-values need not sum to it exactly. In Debug, the existing test-only injected sleep remains in the legacy group but is excluded from the new EndDraw field.

The optional suffix is only attached to the same worst frame, resets when a newer worst frame has no sample, and is omitted for other windows. No new log lines, user content, identifiers, display API queries, network requests or timers. Previous report parsers continue to read the old fields (including the last DXGI count separated by a comma).

Three extra Instant timestamps are only sampled on consecutive Dock frames, with conversions/formatting only when a slow frame qualifies for existing reporting. A standalone synthetic timing probe on one PC measured 75–88 ns added per three timestamps (four alternating A/B pairs of 400,000 iterations), not a whole-app CPU or latency measurement. This does not claim performance improvement or root-cause repair.
