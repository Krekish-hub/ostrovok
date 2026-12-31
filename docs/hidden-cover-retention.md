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

Local Release widget suite: 24 passed, 0 failed, 2 opt-in probes skipped.
Both probes were then run explicitly. The lifecycle test compares every BGRA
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

There is no demonstrated RAM/VRAM performance benefit sufficient for a dedicated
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