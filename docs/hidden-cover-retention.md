# Hidden music cover retention (research, not a release)

Base: public v2.19.9, 557a47ae22b6cdc2ece640e82a536764b91bcaa8.

The previous cover was retained when a visible music tile received artwork B
and became hidden before clock() expired artwork A. The visible-only loop did
not expire hidden tiles. drop_gear() cleared the current GPU bitmap cache but
not the previous cover. This is bounded stale retention, not evidence of an
unbounded leak.

The isolated change expires previous artwork before the visibility filter on
existing wakes, and drops it with GPU resources during fullscreen sleep/device
loss. No new timer, cadence change, trim or DwmFlush. Current originals remain;
visible fades keep their existing duration. The maximum decoded original is
256 x 256 BGRA, shared among tiles rather than duplicated for each tile.

## Evidence and decision

Local Release widget suite: 24 passed, 0 failed, 3 opt-in probes skipped.
All three probes were then run explicitly. The lifecycle test compares every BGRA
pixel after drop_gear/reopen with a fresh current-artwork frame and asserts that
the fading frame differs. Offscreen Direct2D setup is required, not silently
skipped. Tests use synthetic solid BMPs, no media player or personal profile.

Six fresh Release processes, AB/BA/AB. A simulates the old visible-only expiry;
B runs production clock(). Four tiles, one shared 256px original, four real
256px Direct2D bitmaps on one device, hidden window, 150ms settling before each
sample. No forced GPU flush/trim. A->B at 0.1s, hide, clock at 1s, show, hide/show
again, drop GPU resources. Native adapter was hardware (software=false).

| Pair | A Private Usage before/after | B Private Usage before/after |
| --- | ---: | ---: |
| 1 | 65,372,160 / 65,372,160 | 64,126,976 / 64,126,976 |
| 2 | 65,417,216 / 65,417,216 | 64,253,952 / 64,253,952 |
| 3 | 65,409,024 / 65,409,024 | 63,836,160 / 63,836,160 |

Within every process the cleanup delta for Private Usage and DXGI local/nonlocal
was zero. DXGI local was 12,664,832 bytes throughout before/after; nonlocal was
3,534,848 except the first baseline run (3,665,920), also unchanged by cleanup.
The cross-process Private Usage difference already existed BEFORE expiry and
cannot be attributed to this cleanup.

Shared old pixels: 262,144 -> 0 bytes. Held old bitmap logical sizes:
1,048,576 -> 0 bytes. These are ownership/resource dimensions, NOT measured
resident VRAM savings. Current color and repeat reappearance passed in all runs.

Normal hidden expiry alone shows no resident-memory gain sufficient for a dedicated
release. Keep this research separate; no version bump, tag, signing or public
release. Driver caches, compositor residency, mixed-DPI physical monitors,
games and frame latency at 165-240Hz are outside these measurements.

The CI entry script runs the actual Debug --wid worker on synthetic offscreen
geometry, verifies hidden expiry, early fullscreen cleanup, recreation, repeat
show/hide and clean exit. It checks state/draw counts; it does not compare the
Windows compositor's final pixels. It refuses local execution before side effects.
CI outcome is recorded separately; do not infer success from script existence.
The existing setup job still tests the pre-existing 2.19.8->2.19.9 scenario;
it is not proof of migration from public 2.19.9 to a new version.

Next original-plan investigation: background polling (point 2), especially
sys::watch_system battery/RAM/JSON preparation while HIDDEN. Preserve CPU sampling,
fullscreen detection and monitor recovery. No benefit measured there yet.
## Next plan point: background snapshot cost

The native battery()/ram() functions and the JSON/threshold block from
sys::watch_system were copied unchanged into [a standalone probe](probes/sys-hidden-snapshot.rs).
Three fresh optimized processes, 100 warmups and 10,000 calls per process:
1,284 / 1,258 / 1,182 ns per snapshot, 4,518 / 4,504 / 4,362 thread cycles.
Inputs: hidden=true, OPEN=false, sent=null, cpu=37 (synthetic); real power/RAM
values are consumed but never printed. This excludes GetSystemTimes, fullscreen,
game tracking, monitor reposition and the 1-second sleep. It is not a whole-worker
or game measurement. At the current once-a-second cadence this isolated block
is too small to justify a performance change. No sys.rs modification was made.
Other polling paths still need a measured cost before being changed. The original
plan's next broader resource question remains growth across 2.13.0-2.16.0 (point 6).
## Early fullscreen sleep during the fade

A separate probe tests the missing early-sleep case at t=0.1s, before ordinary
expiry. Baseline reproduces the original drop_gear behavior by retaining each
old Cover across the same production resource drop; fixed uses drop_gear directly.
The baseline/fixed stack slots are identical; JSON serialization is deferred until
after samples. Same hardware adapter, four actual 256px old bitmaps, 150ms settle,
no forced flush/trim, three fresh-process pairs AB/BA/AB.

| Pair | A DXGI local before -> after sleep | B DXGI local before -> after sleep |
| --- | ---: | ---: |
| 1 | 12,926,976 -> 8,605,696 | 12,664,832 -> 7,557,120 |
| 2 | 12,664,832 -> 8,605,696 | 12,664,832 -> 7,557,120 |
| 3 | 12,926,976 -> 8,605,696 | 12,926,976 -> 7,557,120 |

Post-sleep local usage was consistently 1,048,576 bytes lower with the fix;
within-process release delta improvement was 786,432 / 1,048,576 / 1,048,576
bytes because initial driver usage varied. Nonlocal after sleep was identical,
1,576,960 bytes. Private Usage release deltas overlapped/noisy; no general RAM
saving is claimed. Baseline still held 262,144 shared original bytes and four
old bitmap references; fixed held neither. Current original identity persisted,
new Gear was created on wake, and the current blue artwork was repainted correctly.

This confirms a small concrete GPU-resource cleanup benefit in this synthetic
four-card early-sleep case, not an unbounded leak or a game FPS improvement.
One ordinary card is a smaller case, and whole-app/physical-game savings were
not measured. Keep the safe cleanup for a future useful release rather than
issuing a version solely for this modest result. No signing or release now.