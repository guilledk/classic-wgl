---
name: classic-testing
description: >
    Automated testing infrastructure for classic-wgl's Rust port.
    Covers CLASSIC_TEST e2e framework, golden trace/pixel harness,
    headless EGL CI, test scenario authoring, and test workflow
    patterns for AI agents.  Use when writing end-to-end tests,
    debugging golden trace mismatches, adding test assertions, or
    diagnosing CI failures.
    Trigger phrases: "CLASSIC_TEST", "end-to-end test", "golden trace",
    "golden check", "headless EGL", "test scenario", "TestAction",
    "AssertKind", "build_test_scenario", "CLASSIC_TEST_FILE",
    "mock GL", "test_should_close", "golden_capture_frame",
    "capture", "screenshot", "contact sheet", "smoke test", "llvmpipe",
    "SwiftShader", "LIBGL_ALWAYS_SOFTWARE".  Section 11 is the capture policy:
    every capture goes through `cargo xtask capture`, on the GPU.
---

> **Capturing frames or screenshots?**  Read §11 first: `cargo xtask capture`,
> hardware GPU, fixed dt, only the frames you need.  Never
> `LIBGL_ALWAYS_SOFTWARE` outside CI parity.

# classic-testing

## 1. CLASSIC_TEST Overview

The `CLASSIC_TEST` env-var triggers the automated end-to-end test runner inside
the normal desktop binary.  When `CLASSIC_TEST` is set to any non-empty
non-zero value, `classic-demo` registers a per-frame runner via
`Engine::set_test_runner` (see `classic-demo/src/testing.rs`): it loads a test
scenario (a sequence of scheduled `TestStep` values), begins executing actions
and assertions frame-by-frame, and sets `test_should_close` when the scenario
completes or the first assertion fails.

Key lifecycle properties:

- **Delta time**: automatically fixed to `1/60` when `CLASSIC_TEST` is active
  (unless `CLASSIC_FIXED_DT` overrides it).  This makes frame scheduling
  deterministic.
- **Frame counter**: `Engine::frame_number()` increments every `frame()` call,
  starting from 0.  Test steps fire when `frame_number()` equals `step.frame`.
- **Completion**: once all steps are processed and any active drag has
  finished, `test_should_close` is set.  On assertion failure only
  `test_failed` is set (and `test_should_close` immediately **only** when
  `CLASSIC_TEST_FAILFAST` is set).  On headless, `test_should_close`
  terminates the `run_loop`.
- **CLASSIC_TEST_FILE**: if set, the scenario is loaded from that JSON file
  instead of the hardcoded default.  Takes precedence.
- **Editor-state persistence**: `editor_state` holds the most recent
  `SetEditor` action so it can be re-applied every frame, compensating for
  `tool_buttons` `on_update` closures that reset `editor_target` via `Rc` sync.
- **CLASSIC_TEST_FAILFAST**: when set, the first assertion failure sets
  `test_should_close` (early exit) instead of just setting `test_failed=true`.
  There is no `panic!` on assertion failure; the desktop main loop turns
  `test_failed` into `process::exit(1)`.

## 2. Test Actions

Each `TestStep` carries a `Vec<TestAction>`.  All actions are mapped in
`run_test_frame` and directly modify `Engine` input/editor/entity state:

| Action | JSON key | Description |
|---|---|---|
| `SetEditor` | `setEditor` | Sets the editor target (`"height"` or `"tilemap"`), height delta, height mode (`"blend"` / `"set"`), and tile id. Equivalent to clicking a tool button. |
| `Drag` | `drag` | Simulates a mouse drag from `(from)` to `(to)` over `hold_frames` frames. Interpolates `mouse_iso_pos` linearly, then calls `apply_editor_selection` on the final frame. |
| `OpenMenu` | `openMenu` | Opens the dev menu panel by setting `panel_menu_open=true` and enabling the `menu_panel_e` entity. |
| `EnableTextDemo` | `enableTextDemo` | Activates the text showcase panel. Sets `editor_target="textDemo"` and enables the `text_showcase_e` entity. |
| `MouseMove` | `mouseMove` | `{x, y}`: hover only — moves the scripted pointer (`ScriptedInput::move_to`) from the next frame on; it stays (`mouse_pos`, and `mouse_axis` from the viewport). |
| `MouseClick` | `mouseClick` | `{x, y, button}`: the same full click as `click` (it used to write the input after the update closures, which the next frame's platform snapshot overwrote). |
| `LogVehicle` | `logVehicle` | `{name}`: log the vehicle's tile position, heading and chassis pitch / roll (degrees) on the `test` channel (`[logVehicle] … pitch 13.70 roll 0.00`), for captures that report a tilt. |
| `VehiclePlay` | `vehiclePlay` | `{name, layer, clip, speed = 1, repeat = 0}`: `Engine::vehicle_play` (name exact, else the bare part of an `ns::name`): a layer clip (a tool's `fold` / `work`), `speed` multiplying its fps, `repeat` 0 looping, n holding the end frame. |
| `VehicleGotoPose` | `vehicleGotoPose` | `{name, x, y, heading}`: `Engine::vehicle_goto_pose` (name exact, else the bare part of an `ns::name`); the route installs when the search resolves (`Engine::vehicle_goto_autopoll`). |
| `Click` | `click` | `{x, y, button}`: a full click through the platform input path (`ScriptedInput::click`): pressed on the next frame, released on the one after, the pointer left at `x, y`.  Runs the player's flow: RTS point-select on release, collider click handlers and guest hover events, the guest's click and pointer reads (e.g. select the lunar mule, then click ground to move it). |
| `ClickIso` | `clickIso` | `{tx, ty, button = 0}`: a full click at iso tile `(tx, ty)` (terrain height), projected through the current camera (`Engine::iso_to_screen_px`). |
| `ClickEntity` | `clickEntity` | `{name, button = 0}`: a full click on entity `name`'s ground anchor (its `Transform` tile position at terrain height) through the current camera; the name is exact, else the bare part of an `ns::name`. |
| `MoveIso` | `moveIso` | `{tx, ty}`: hover only, the pointer to iso tile `(tx, ty)`; it stays. |
| `KeyPress` | `keyPress` | `pressed: true` queues the key on `Engine::scripted_input`: `keys_pressed` for one frame and `keys_down` until a `pressed: false` step releases it. **Delivered on the next frame** (a step at frame N is seen by the guest/update closures at N + 1): the runner runs after the update closures, and `frame` rebuilds `input` from the platform snapshot, merging the scripted keys right after it. Assert the effect one frame later. Key strings follow winit 0.30 `PhysicalKey::Code` debug naming (`"F9"`, `"Space"`, `"KeyW"`, etc.). |
| `Wheel` | `wheel` | Sets `input.mouse_wheel`. The engine's wheel-decay logic runs after the test frame, so wheel values may need to be set immediately before assertions that depend on them. |
| `Wait` | `wait` | No-op; only useful as a sentinel in the JSON. Frame-based waiting is achieved by scheduling a step on a later frame. |
| `SetCameraIso` | `setCameraIso` | Centers the camera on iso tile `(tx, ty)` at the given `scale` (via `Engine::iso_to_screen` + `set_camera`). Useful for framing a sprite for pixel assertions. |
| `SetMouseIso` | `setMouseIso` | Same as `moveIso` (the scripted pointer). Scripted mouse input is applied after the platform snapshot each frame, so it also holds in a native window once set. |
| `SetEntityPos` | `setEntityPos` | Sets a named entity's `Transform.position` to `(x, y, z)` **and arms a persistent per-frame override** (`runner.pos_override`), so a mouse-following guest (which re-writes the position every frame) can't steal the placement. `z` is in px (metres × `PPM_TARGET`). |
| `SetSpriteFrame` | `setSpriteFrame` | Calls `Engine::set_sprite_frame(name, frame)` **and arms a persistent per-frame override** (`runner.frame_override`), keeping a packed-atlas sprite on a chosen pitch/roll frame even though the guest recomputes it from the terrain each frame. |
| `Camera` | `camera` | `{"follow": "<name>", "zoom": 0.3}` or `{"tile": [x, y]}` (zoom defaults to 1): **arms a persistent per-frame camera pin** (`runner.camera`), re-applied after the guest's own framing.  `follow` is an exact entity name, else the bare part of an `ns::name` (`rocket` finds `lunar::rocket`); emitters and lights frame their resolved attachment point (`Engine::named_world_point`), anything else its ground point plus animated rig offset.  The camera centres 1.5 m above the point.  `{}` releases the pin.  Pair with `CLASSIC_GOLDEN_PNG=<frames>` for review captures (§ "Review captures"). |
| `SpawnVehicles` | `spawnVehicles` | `{"vehicle": "mule", "count": 200, "origin": [4.5, 4.5], "cols": 16, "spacing": 2.6, "prefix": "stress", "heading_step_deg": 23, "spin_deg_per_sec": 30}`: spawns `count` vehicles of the def `vehicle` (exact name, else the bare part of an `ns::name`) on a `cols`-wide grid, named `{prefix}{i}`, each at heading `i · heading_step_deg`; a nonzero `spin_deg_per_sec` turns them all in place every frame from then on (**persistent**, `runner.spin`).  For stress and review scenes (e.g. the sprite-batching perf run: 200 mules in `unittest` under `CLASSIC_PERF`). |
| `SpawnEntities` | `spawnEntities` | A `state.json`-shaped `{"entities": {"<name>": {"components": [...]}}}` object, loaded with `Engine::load_state` (names get the boot namespace; give textures / frame names / tilemap their qualified `ns::` names).  For review scenes built from hand-placed sprites, e.g. the anchor-depth check composing a v2 mule hull + lift + cargo from their sheets. |

Drag simulation detail: the drag is processed by `run_test_frame`'s drag state
machine.  On frame `start+0` it sets `selection_iso_begin=mouse_iso_pos=from`
and `selection_mode=1`.  On interim frames (`rel > 0 && rel < hold`) it
interpolates `mouse_iso_pos` by `from.lerp(to, rel/hold)`.  On frame
`start+hold` it sets `selection_iso_end=to`, `selection_mode=-1`, and lets the
`on_selection_end` hook (demo `apply_editor_selection`) run.  The drag state is
then cleared along with `editor_state`.

## 3. Assertions

Each `TestStep` carries a `Vec<TileAssertion>`, a struct with `kind`,
`region`, `expected`, and `log` fields.  `region` is `(x1, y1, x2, y2)` in
tile coordinates for spatial assertions; its meaning varies by assertion kind.

| AssertKind | JSON key | Semantics |
|---|---|---|
| `Height` | `height` | Iterates `region` (exclusive on `x2`, `y2`) and checks `tilemap.height_data[index] == expected` with tolerance ±0.01.  Height data is `(size_x+1) × (size_y+1)` vertices. |
| `Tile` | `tile` | Iterates `region` and checks `tilemap.data[index] == expected` (exact match, `u32`).  Tile data is `size_x × size_y`. |
| `UiTextCentered` | `uiTextCentered` | Walks `menu_panel_e` children, checks each row's first child `SdfText` position vs `row.pos + row.size/2 - child.size/2`, with tolerance = `expected` pixels. |
| `UiEnabled` | `uiEnabled` | Checks whether `text_showcase_e` is enabled (matching `expected != 0.0`). |
| `CameraAt` | `cameraAt` | `region = (ex, ey, ez, expected_scale)`.  Checks `camera.position` against `(ex, ey, ez)` with default tolerance 1.0 in position and 0.01 in scale.  `expected` overrides the tolerance if > 0.  If `region.3 == 0`, scale defaults to 1.0. |
| `EntityVisible` | `entityVisible` | Uses `log` as the entity name lookup key in `Engine::names`.  Checks `is_disabled` matches `expected != 0.0`. |
| `EntityPos` | `entityPos` | Uses `log` as the entity name.  `region = (ex, ey, ...)`.  Checks `Transform::position.x/y` within tolerance (default 1.0) of `(ex, ey)`.  `expected` overrides tolerance if > 0. |
| `PixelAtEntity` | `pixelAtEntity` | **GPU-only.** Uses `log` as the entity name; projects its iso position (plus an optional tile-space `offset: [dx, dy]`) to screen pixels (`render_order::iso_to_screen_px`) and reads the framebuffer pixel (`Gfx::read_pixel_rgba`). With `color` set, checks all 4 channels within `expected` tolerance; with `color` absent/null, checks alpha `>= expected`. The `offset` lets a test sample a sprite's footprint corner (e.g. `[-1.735, 1.735]` = front-bottom) rather than only its ground anchor — this is how the shipping-container corner-ghost regression was pinned down. |

`PixelAtEntity` is the render-order / depth-occlusion assertion (per-texture
depth maps, ghost pass).  It reads the previous frame's framebuffer (the test
runner runs before `begin_frame`), so schedule it after the scene settles.
It needs a real GL depth-test driver — validate ghost/occlusion assertions
headless on the GPU (`cargo xtask capture native`, §11); do not trust an
llvmpipe-only result for them.

On failure, each assertion logs a diagnostic line via the `Test` instrument
channel.  The test result string is pushed to the runner's `results` vector
for the completion summary (`"=== CLASSIC_TEST COMPLETE: X/Y assertions
passed ==="`).

## 4. Writing a Test Scenario

Scenarios are `Vec<TestStep>` values.  Each lives in
`tests/scenarios/<name>.test.json` and is registered in the `SCENARIOS` table
in `classic-demo/src/testing.rs`, which `include_str!`s it so a run never
depends on the process cwd.  An ad-hoc scenario can still be passed by path
through `CLASSIC_TEST_FILE`, which takes precedence over everything below.

### 4a. Selecting a scenario

`CLASSIC_TEST=<name>` picks `tests/scenarios/<name>.test.json`.  An unknown
name panics with the list of known ones — it does **not** silently fall back
to the default, which is how three scenarios sat unrun.

`CLASSIC_TEST=1` / `true` / `all` / `default` are all aliases for the
`default` scenario.  `all` is a misnomer kept for compatibility: CI,
AGENTS.md and the golden runbooks all use it, and the demo baseline's golden
capture frame is derived from the default scenario's last step, so
repointing `all` would silently invalidate that baseline.

**A scenario is bound to one ROM**, because it names entities and those names
are namespaced by the ROM that declares them.  There is no "run everything in
one process":

| scenario | ROM | invocation |
|---|---|---|
| `default` | `demo` | `CLASSIC_TEST=all` (CI golden) |
| `render_order` | `lrvtest` | `CLASSIC_ROM=rom:lrvtest CLASSIC_TEST=render_order CLASSIC_FIXED_DT=0.016666668 CLASSIC_WIDTH=1280 CLASSIC_HEIGHT=720` (CI) |
| `rocket` | `lunar` | `CLASSIC_ROM=rom:lunar CLASSIC_TEST=rocket CLASSIC_FIXED_DT=0.05 CLASSIC_FRAMES=225 CLASSIC_WIDTH=1280 CLASSIC_HEIGHT=720` (CI) |
| `lighttest` | `lighttest` | `CLASSIC_ROM=rom:lighttest CLASSIC_TEST=lighttest CLASSIC_NO_UI=1 CLASSIC_FIXED_DT=0.016666668 CLASSIC_FRAMES=62 CLASSIC_WIDTH=1280 CLASSIC_HEIGHT=720` (CI, + golden) |

Two `classic-demo` unit tests keep the table honest:
`scenario_table_covers_the_directory` (a file not in `SCENARIOS` is
unreachable) and `every_registered_scenario_parses` (a scenario whose JSON has
rotted past the `TestStep` schema is a test that cannot run).

**Entity names in assertions must be namespaced** (`lunar::rocket`,
`lunar-common::lrv`), matching what the ROM rewrite passes produce.  Dump the
real names with
`CLASSIC_GOLDEN=update CLASSIC_GOLDEN_DIR=<tmp> CLASSIC_FRAMES=60` and grep
`"name"` out of the emitted trace — note the default capture frame is 55, so
`CLASSIC_FRAMES` must exceed it or nothing is written.

### JSON format

The JSON file is an array of step objects:

```json
[
  {
    "frame": 2,
    "actions": [{"openMenu": null}],
    "assertions": [],
    "log": "open dev menu"
  },
  {
    "frame": 5,
    "actions": [{"setEditor": {"target": "height", "heightDelta": 2, "heightMode": "blend", "tileId": 0}}],
    "assertions": [],
    "log": "set height editor"
  },
  {
    "frame": 13,
    "actions": [],
    "assertions": [
      {"kind": "height", "region": [10, 10, 14, 14], "expected": 3.0, "log": "height blend applied"}
    ],
    "log": "verify height"
  }
]
```

### Step scheduling

`frame` field is relative to `debug_frame` (starting at 0 after all `init_*`
calls).  Actions execute immediately on that frame.  Assertions run after
actions, before rendering.  Drags span multiple frames — schedule the
assertion step for after `hold_frames` elapses, plus a few frames for mesh
rebuild (height/tile changes need 2-3 frames for the mesh rebuild to
complete).

### TileAssertion fields

- `kind`: one of `"height"`, `"tile"`, `"uiTextCentered"`, `"uiEnabled"`,
  `"cameraAt"`, `"entityVisible"`, `"entityPos"`.
- `region`: `[x1, y1, x2, y2]`.  For spatial assertions, exclusive on `x2`,
  `y2` (iterates `y` from `y1` to `y2-1`, `x` from `x1` to `x2-1`).
  For `CameraAt`: `(ex, ey, ez, scale)` in world units.  For `EntityPos`:
  `(ex, ey, 0, 0)` in world units.
- `expected`: `f32`.  Used as the target value for height/tile assertions,
  tolerance for `UiTextCentered`/`CameraAt`/`EntityPos`, or boolean intent
  for `UiEnabled`/`EntityVisible`.
- `color`: `[r, g, b, a]` (optional) — expected RGBA for `PixelAtEntity`;
  absent/null = opacity-only (alpha `>= expected`).
- `offset`: `[dx, dy]` (optional, default `[0,0]`) — tile-space offset added to
  the entity's position for `PixelAtEntity`, so a test can sample a footprint
  corner instead of the ground anchor.
- `log`: free-form description, emitted on pass/fail.

## 5. Scenario Authoring Workflow

When adding a new end-to-end test scenario, follow this workflow:

1. **Instrument the target feature** with `CLASSIC_LOG=Test` to see step and
   assertion output during manual runs.  This confirms the feature is
   reachable via test actions.

2. **Write the JSON scenario file** with conservative frame numbers.  Leave
   at least 2-3 frames between a drag action and its assertion step to allow
   mesh rebuild.  For UI assertions, leave 1-2 frames for layout refresh.

3. **Run locally with CLASSIC_GOLDEN=check** to verify the scenario passes:
   ```
   CLASSIC_TEST=1 CLASSIC_FRAMES=60 CLASSIC_TEST_FILE=path/to/scenario.json cargo run -p classic-desktop
   ```

4. **Update the golden trace** if the scenario changes the render output:
   ```
   CLASSIC_HEADLESS=1 CLASSIC_FRAMES=60 CLASSIC_TEST_FILE=path/to/scenario.json CLASSIC_GOLDEN=update cargo run -p classic-desktop
   ```

5. **Verify headless** — the scenario must also pass headless:
   ```
   CLASSIC_HEADLESS=1 CLASSIC_FRAMES=60 CLASSIC_TEST=all CLASSIC_GOLDEN=check cargo run -p classic-desktop
   ```

6. **Commit the scenario file and updated golden baselines** together.

7. **Check CI** — the golden job in CI runs with libEGL + Mesa llvmpipe (the
   runner has no GPU; locally the same steps run on the GPU, see §7).
   Flaky tests that pass locally but fail in CI usually indicate an
   uninitialized default or nondeterminism in the render loop (check
   that `begin_frame` always resets state, and that entity spawning
   order is deterministic across init stages).

8. **Read the layout map** — a `CLASSIC_GOLDEN=update` run writes
   `{golden_dir}/baseline.layout.txt`; a `check` run writes
   `target/classic-test/baseline.layout.txt`.  Skim it to confirm a
   sprite/text landed in the expected screen rect without pixel vision
   (see §6 "Layout map").

### Interactive debugging

Set `CLASSIC_TEST_FAILFAST=1` to exit on the first assertion failure (there is
no `panic!` — the desktop main loop turns `test_failed` into a non-zero exit
code).  Combine with `CLASSIC_UI_DEBUG=1` to dump UI entity positions for the
first 120 frames.  Use `CLASSIC_LOG=Test,golden` for per-frame test output and
golden comparison details.

## 5b. The scene / golden matrix

There are three committed golden baselines — **traces only**: never commit a
`baseline.png` (capture pixels to a scratch `CLASSIC_GOLDEN_DIR` to look at
them).

| `CLASSIC_GOLDEN_DIR` | Scene | Distinguishing flags | Guards |
|---|---|---|---|
| `tests/golden/baseline` | demo | `CLASSIC_TEST=all` | e2e assertions + demo render |
| `tests/golden/lunar` | lunar | `CLASSIC_ROM=rom:lunar CLASSIC_FIXED_DT=0.016666668` | procedural terrain, rocket anim |
| **`tests/golden/lighttest`** | **lighttest** | **`CLASSIC_ROM=rom:lighttest CLASSIC_TEST=lighttest CLASSIC_NO_UI=1`** | **lighting, shadows, spots, static sprites** |

**`lighttest` is the lighting reference** (classic-roms' `lighttest` ROM): a
30° sun over a ramp/mound course, three containers, two LRVs and the rocket
model as casters, a 4x4 grid of coloured point lights, two spots, parented
lights and three guest-orbited ones — change anything about lighting and
look at it.  Its scenario asserts three colours, each tied to a bug it
guards: the red container's top (static packed sprites, #117), a spot pool
on the ground (#118) and the rocket's sun shadow on the ground.  Each was
shown to fail with its subject removed (no spots, `CLASSIC_SHADOWS=0`, the
pre-#117 engine); the pre-#115 engine's `NO_UI` nav overlay fails all three.
The trace is deterministic under the fixed timestep (the orbiting lights
move on the frame clock).

```bash
# look at the lighting reference
cargo xtask capture native --rom rom:lighttest --scenario tests/scenarios/lighttest.test.json \
  --no-ui --frames 61 --out /tmp/lit
```

Whenever you re-baseline a trace golden, regenerate and look at its PNG as
well: `basetest-lit`'s trace was re-baselined twice after its containers
vanished, and the trace could not see it.

The trace goldens and the colour assertions hold on the GPU and on CI's
llvmpipe alike, so run them on the GPU locally.  `LP_NUM_THREADS=0` matters
only *under* llvmpipe (its multithreaded rasteriser races on the sprite
ghost-pass depth rendering): CI sets it, and so does `capture --software`.

## 5c. Writing assertions that can actually fail

A cautionary tale worth generalising: the directional shadow map shipped
completely non-functional while five unit tests and every golden passed.

- **The tests asserted a weak invariant.**  They checked that the light-space
  box corners "land inside NDC `[-1,1]`" — which is also true of a fully
  degenerate projection.  The tests that caught the bug assert *physical*
  contracts: the sun's elevation as the shadow map sees it (2.7° vs the
  authored 30°), and that a caster lands within one shadow-map texel of the
  ground it shadows (73.7 texels vs <1).
- **Beware assertions that are true by construction.**  The first attempt built
  the receiver as `caster - light_dir * t`; an orthographic projection along
  `light_dir` maps any such pair to a single texel *regardless of the bug*.
  Both endpoints must go through the real vertex transform.
- **Expect existing tests to encode the bug.**  Three tests had asserted the
  buggy behaviour as correct and had to be rewritten.  When a test fails after
  a fix, check whether it was testing the defect before "fixing" the fix.
- **The framebuffer alpha channel is blend bookkeeping, not visibility.**  A
  sprite's semi-transparent edge texels leave `srcA² + (1 − srcA)` in the
  alpha channel over opaque terrain (0.7607843 for a 0.4 texel), so an
  alpha-only `pixelAtEntity` on a silhouette edge flips between drivers,
  and one over terrain passes even when the sprite is gone.  Assert
  *colour* at a point a captured PNG shows is solid and distinct from what
  lies behind it, check a 2–3 px radius holds on hardware GL and on
  llvmpipe, and run a negative control (entity moved, frame changed, or a
  frame where it is not yet in shot) that must fail.
- **Goldens do not protect an effect you cannot see.**  A partial-strength
  effect (shadow strength `0.65`) makes "broken" and "subtle" numerically
  similar.  Turn the effect to full strength during bring-up, and use a debug
  view (`CLASSIC_SHADOW_DEBUG=1`) that isolates it.

## 6. Golden Trace Harness

The golden trace harness captures a deterministic, frame-by-frame record
of every draw call — model matrices, textures, sort order, camera state,
and per-kind draw counts — for comparison against committed reference files.

### JSONL format

Each golden capture produces one JSON lines file.  The first line is a
header object containing `tag`, `frame`, `viewport`, `camera` (position,
scale, matrix), and `counts` (per-kind draw call count).  Each subsequent
line is a `TraceItem`: `order` (z-sort depth), `kind` (e.g. `Tilemap`,
`IsoSprite`, `SdfText`, `UiRect`, `UiSprite`, `Sprite`), `name` (debug
name), `model` (16-element matrix via `glam::Mat4::to_cols_array()`, i.e.
column-major), `camera_ignored` (bool), and optional `texture`, `frame`,
`color`.

Each `TraceItem` also carries a `screen` rect (`[x, y, w, h]`, top-left
origin pixels) computed in pure Rust via `golden::project_rect` — but it is
`#[serde(skip)]`'d, so it never appears in the JSONL and never affects the
line-by-line golden comparison.  It only feeds the layout map below.

### Operation

- **Capture timing**: `golden_capture_frame` defaults to `last_test_step.frame + 1`.
  On that frame, a `TraceCollector` is created and every draw call pushes a
  `TraceItem` with its model matrix, texture, and metadata.
- **CLASSIC_GOLDEN=check**: after rendering the capture frame, the trace is
  serialized and compared line-by-line against
  `{CLASSIC_GOLDEN_DIR}/baseline.trace.jsonl` (default
  `tests/golden/baseline`; see the scene/golden matrix in §5b for the four
  committed baselines).  On mismatch, the actual trace is
  written to `target/classic-test/baseline.actual.trace.jsonl` for CI artifact
  upload.
- **CLASSIC_GOLDEN=update**: overwrites the reference file with the current
  output.
- **Baseline location**: `tests/golden/baseline/baseline.trace.jsonl`
  (70 lines, covering 5 `IsoSprite`, 54 `SdfText`, 1 `Sprite`, 1
  `Tilemap`, 7 `UiRect`, 1 `UiSprite`).

### Layout map (CLASSIC_GOLDEN_LAYOUT)

Alongside the trace, the harness emits a **layout map** — a deterministic,
GPU-free text rendering of *what is drawn where* — so a text-only model can
"look at" the frame without reading pixels.  It is on by default whenever
`CLASSIC_GOLDEN` is set (disable with `CLASSIC_GOLDEN_LAYOUT=0`).

- **On `update`**: written to `{CLASSIC_GOLDEN_DIR}/baseline.layout.txt`.
- **On `check`**: written to `target/classic-test/baseline.layout.txt`
  (always, not only on mismatch), so an author can read it on a passing run.

Format: a `#`-prefixed header line (frame, viewport, camera pos/scale), a
`#`-prefixed column header, then one fixed-width line per draw item sorted by
`order` — `name`, `kind`, `order`, `x y w h` (screen rect), `texture`, `color`.
The `screen` rect is the axis-aligned bounding box of the item's unit quad
after `(camera or identity) · model`; for `Tilemap` it is the projected
iso-extent diamond (`(0,0)..(size_x,size_y)` through `iso_camera_px`).
This is not part of `compare_traces`, so it cannot fail a golden run.

### Pixel golden (CLASSIC_GOLDEN_PNG)

An additional pixel-comparison mode that captures an RGBA framebuffer via
`CLASSIC_OFFSCREEN=1` (implied by `CLASSIC_HEADLESS`).  After `glFinish`,
the render target is read, vertically flipped, and compared pixel-by-pixel
against `tests/golden/baseline/baseline.png` with per-channel tolerance
controlled by `CLASSIC_GOLDEN_TOL` (default 2).  A match is accepted if
pixel differences exceed 0.1% or less of total pixels.

This mode is NOT run in CI by default because software rasterizer pixel
output depends on the Mesa version.  It remains available for manual use
and can detect large-scale rendering regressions (missing draw calls,
wrong textures) even with the tolerance.

### Review captures (CLASSIC_GOLDEN_PNG=<frames>)

`CLASSIC_GOLDEN_PNG` also takes a comma-separated frame list instead of
`1`: at each listed frame the offscreen target is written to
`{CLASSIC_GOLDEN_DIR}/frame_NNNNN.png` (`golden::capture_png`), whether or
not `CLASSIC_GOLDEN` is set.  `1`/`true`/`yes` keep the pixel-golden
meaning above, so a single frame 1 is spelled `1,1`.  This is how motion
(particles, model clips) is looked at: always point `CLASSIC_GOLDEN_DIR` at
a scratch directory, look at the PNGs, never commit them.

Frame the shot with a scenario (`CLASSIC_TEST_FILE`): a `camera` step pins
the camera every frame on a named entity (`follow`) or an iso tile (`tile`),
and the run ends after the last step, so a final empty step at the last
capture frame keeps it alive.  The lunar rocket lands over ~12 s of game
time (touchdown ~10 s), so a coarse `CLASSIC_FIXED_DT` reaches it quickly:

```bash
cat > /tmp/fx.test.json <<'JSON'
[
  { "frame": 0, "actions": [{ "camera": { "follow": "rocket", "zoom": 0.3 } }],
    "assertions": [], "log": "follow the rocket" },
  { "frame": 220, "actions": [], "assertions": [], "log": "end" }
]
JSON
cargo xtask capture native --rom rom:lunar --scenario /tmp/fx.test.json \
  --dt 0.05 --frames 120,180,200,220 --out /tmp/fx
```

That is the helper (§11) setting exactly these variables, on the GPU, plus a
contact sheet; do not spell the env out by hand.

### Common golden mismatch causes

- **Mesh rebuild timing**: tile/height edits need 2-3 frames for the
  tilemap mesh to regenerate.  If `golden_capture_frame` is too soon, the
  trace will miss updated geometry.
- **UI layout timing**: UI layout runs on `refresh_layout()` which is
  called at the start of `frame()`.  If a test action opens a panel on
  frame N, the layout won't reflect it until frame N+1.
- **Entity naming**: trace items use `DebugName` component as the `name`
  field.  If an entity lacks `DebugName`, the name falls back to a hex
  entity ID string, which is nondeterministic between runs and platforms.
  Always ensure traced entities have deterministic `DebugName` components.
- **Entity-ID renumbering (expected re-baseline, not a regression)**: when a
  scene gains or loses entities, the golden mismatch is often *pure* `name` /
  `e#N` entity-ID renumbering — geometry, color, and model matrices are all
  unchanged, only the per-entity `name` shifts because hecs reuses entity IDs
  in spawn order.  This is the expected re-baseline, not a rendering
  regression.  How to tell: the `expected` vs `actual` lines differ only in
  the `"name":"e#N"` field (everything else matches byte-for-byte).
- **Mesa version drift**: the *pixel* golden is sensitive to the renderer and
  the Mesa version (trace goldens are not: they read identically on the GPU
  and on llvmpipe).  Compare a pixel baseline only against one taken on the
  same renderer; for CI's llvmpipe that means `capture native --software`.  When updating baselines, always regenerate both trace and
  pixel baselines from the same run.

## 7. Headless EGL CI

The CI golden job runs in a headless environment with no window system:

- **Binary**: `cargo build -p classic-desktop` (the native binary).
- **System packages**: `libegl1-mesa-dev`, `libgl1-mesa-dri`, `libgbm-dev`,
  `libx11-dev` (libx11 is needed at link time even though headless never
  opens an X11 window — the winit crate links against it).
- **Environment**:
  - `LIBGL_ALWAYS_SOFTWARE=1` — forces Mesa's llvmpipe software rasterizer.
  - `EGL_PLATFORM=surfaceless` — enables surfaceless EGL contexts, no
    display server required.
  - `CLASSIC_HEADLESS=1` — selects the `HeadlessPlatform`, which dynamically
    loads `libEGL.so.1` and creates a pbuffer surface + desktop OpenGL 3.x
    context (`EGL_RENDERABLE_TYPE = EGL_OPENGL_BIT`, not GLES).
  - `CLASSIC_FRAMES=60` — limits the headless run loop to 60 frames.
    The headless `run_loop` ignores `should_close` from test completion
    and waits for this limit, giving golden capture time to occur after
    the last test step.
  - `CLASSIC_TEST=all` — loads the hardcoded scenario.
  - `CLASSIC_GOLDEN=check` — compares trace (and pixel if enabled)
    against committed baselines.
- **Artifacts**: on failure, `target/classic-test/` is uploaded as a CI
  artifact, containing `baseline.actual.trace.jsonl`.

### Running locally

Inside `nix develop`, on the GPU (do not copy CI's `LIBGL_ALWAYS_SOFTWARE` /
`LP_NUM_THREADS`: the steps give identical results on both renderers, and
the GPU is ~6x faster — §11):

```
CLASSIC_HEADLESS=1 CLASSIC_FRAMES=60 CLASSIC_TEST=all CLASSIC_GOLDEN=check cargo run -p classic-desktop
```

To update baselines:

```
CLASSIC_HEADLESS=1 CLASSIC_FRAMES=60 CLASSIC_TEST=all CLASSIC_GOLDEN=update cargo run -p classic-desktop
CLASSIC_HEADLESS=1 CLASSIC_FRAMES=60 CLASSIC_TEST=all CLASSIC_GOLDEN=update CLASSIC_GOLDEN_PNG=1 cargo run -p classic-desktop
```

## 8. Unit Test Patterns

### Test parallelism

Tests run in parallel (`cargo test`, no `--test-threads=1`).  The component
registry is a populate-once `OnceLock<Vec<ComponentReg>>` (read-only after
`register_all_components()`), and the `CLASSIC_LOG` channel table is guarded
by a per-test mutex in `classic-core/tests/instrument.rs`.

### `instrument::reset_for_test`

Tests that interact with the `CLASSIC_LOG` channel system should call
`classic_core::instrument::reset_for_test()` to zero out the atomic level
table, and hold the `SETUP_LOCK` guard across setup + assertions (see
`classic-core/tests/instrument.rs`).  This prevents test ordering from
leaking channel levels.

### Mock GL approach

`classic-gfx` and `classic-engine` currently have **no unit tests with mock
GL**.  The render layer (`Gfx`, shaders, draw functions) is covered
indirectly through the golden trace harness, which captures model matrices
and draw metadata without requiring pixel readback.  The design intent is
that a future mock GL backend would implement the `glow::HasContext` trait
with a recording proxy, allowing unit tests to verify GL call sequences.

### Test module layout

- `classic-core/tests/` — integration tests (instrument, registry).
- `classic-demo/src/testing.rs` — test types, scenario builder, and the runner.
- `classic-gfx/src/golden.rs` — trace types, serialization, comparison.
- `tests/golden/` — committed baselines (trace JSONL, PNG).

## 9. Known-divergent / non-functional

- **`render_order` and `rocket` are revived and in CI.**  Both were re-derived from captured frames (hardware Mesa, and
  llvmpipe single- and multi-threaded) with a freshly fetched ROM set.
  - `render_order` (ROM `lrvtest`) used to read alpha 0.7607843 at the `lrv`
    and `lrvWheelFl` ground origins under llvmpipe and 1.0 on hardware GL.
    The frame shows **no ghosting anywhere**: every alpha-below-1 pixel is a
    one-texel outline along a sprite silhouette (section 5c), and both old
    sample points sat on such an edge.  `lrvWheelFl`'s ground origin is
    moreover *behind the chassis* on screen (its `lrvTireFl` fender is the
    upper, far-side one), so "opaque at the ground origin" was ill-posed.
    It now asserts colour: the chassis's dark instrument box
    (`lrv` + `[-0.58, -0.85]`, `[0.094, 0.125, 0.18] ± 0.12`) and the FL
    fender's orange (`lrvWheelFl` + `[0.7, -1.4]`, `[0.7, 0.42, 0.16] ± 0.2`).
    Negative controls fail: the body on another heading frame, and the FL
    tire moved away (the sample reads bare regolith).
  - `rocket` (ROM `lunar`): the lunar guest relocates the rocket to a
    generated landing zone at **(317.5, 277.5)** (not `state.json`'s
    (100.5, 100.5)), and the `landing` clip holds it ~100 m up early on;
    it touches down at t ≈ 10 s and stays put (a cargo box appears from
    t ≈ 13 s).  The scenario frames that anchor at scale 0.3 and asserts at
    frame 220 **under `CLASSIC_FIXED_DT=0.05`** (t = 11 s; the same landed
    pose as frame ~620 at 1/60, at a third of the llvmpipe cost): the black
    base band (`+ [4.0, -6.75]`, `[0.039, 0.039, 0.047] ± 0.1`) and a light
    body panel (`+ [10.25, -7.0]`, `[0.722, 0.71, 0.741] ± 0.1`).  Both
    offsets stay on the flat stamped pad — `iso_to_screen_px` projects at
    the terrain height of the *offset* tile, so a large up-screen offset
    would couple the sample to off-pad terrain.  Run at 1/60 it fails
    (frame 220 is mid-descent; both samples read regolith).  A `lunar`
    republish that moves the landing zone needs these re-measured.
  - `container_ghost` was deleted along with the `container` scene it
    targeted (a one-off, never-published classic-roms test scene).  Its
    only runnable retarget, the retired `basetest`'s `containerA`, passed
    6/6 *vacuously* — those containers rendered no pixels, so every sample
    read opaque terrain.

- **`basetest` was retired.**  Its two containers (`lunar-common::
  shippingContainerBody` frame 56, a non-empty atlas rect) were drawn every
  frame but produced no pixels against the current ROM set on both HEAD and
  the `a5fb6e3` engine, while its `basetest-lit` golden PNG (`4aee082`) still
  showed them.  Separately, its CI step ran under `CLASSIC_NO_UI=1`, which
  until then left the nav-mesh overlay visible and painted the map flat
  `common::navTileset` blue.  Without its containers the scene was a near-
  flat plain (12.5k px of shadow vs ~110k with them), so it was removed
  rather than repaired.  The container loss was an engine bug, not ROM
  content: hydration never namespace-qualified a static `IsoSprite.frame_name`,
  so the bare `shippingContainerBody_56` missed the frame table's
  `lunar-common::` key (fixed in #117).

- **`Wait` action is a no-op**: the `Wait { frames }` action does nothing
  in `run_test_frame`.  To wait, schedule a `TestStep` on a later frame
  number with no actions.  The `Wait` variant exists in the type definitions
  for forward compatibility with a potential wait-until render-complete
  mechanism.

- **No pixel golden in CI**: `CLASSIC_GOLDEN_PNG=1` is not set in
  `.github/workflows/ci.yml`.  Pixel comparison is sensitive to the Mesa
  llvmpipe version and produces false positives across Ubuntu image
  updates.  The trace golden provides adequate coverage.  Tolerant *point*
  assertions are different: `render_order` and `rocket` each sample two
  pixels chosen from a captured frame to sit inside a 5–7 px solid patch, with
  a per-channel tolerance of 0.1–0.2, and hold on hardware GL and llvmpipe
  alike.

- **No headless on macOS or Windows**: `HeadlessPlatform` dynamically loads
  `libEGL.so.1` and is Linux-only.  CI golden tests only run on
  `ubuntu-latest`.  Local golden development on macOS requires a native
  window (omit `CLASSIC_HEADLESS`).

- **No incremental trace diffing**: mismatched traces produce a
  line-by-line diff capped at 40 lines.  For large diffs, the full actual
  trace in `target/classic-test/` must be examined manually.

- **`editor_state` is cleared after drag completion**: after the selection
  end (which runs the demo's `apply_editor_selection` hook), the runner's
  `drag_state` and `editor_state` are set to `None`.  A subsequent `SetEditor`
  action is required before another drag.

- **No multi-scenario support**: at most one scenario runs per invocation.
  The runner processes `STEPS` as a `LazyLock`, computed once per process
  lifetime.  Running multiple scenarios requires separate invocations.

- **No headless assets check**: CI runs `cargo xtask fetch-roms` before
  building, which verifies each ROM against the published `roms.json` sha256
  index (and now fails loudly when the index is absent, unless
  `--skip-verify`).  A stale `roms/out/` is caught by that sha256 check, not a
  build-time error.

## 10. Cross-repo integration checks (classic-roms ↔ classic-wgl)

The asset→ROM→engine boundary is validated outside this repo by `classic-roms`
(`cargo xtask check` / `cargo xtask diff`) and by a manual smoke boot:

- **`cargo xtask check`** (classic-roms) validates every name a scene
  references (textures/animations/grids/fonts/vehicles/entities) against the
  `dist.json` catalog and fails loudly on a dangling reference, plus the
  catalog staleness check (`manifest_version` + `catalog_source_hash` vs the
  assets checkout).  This is the check class that would have caught the
  rocket-landing regression at build time.
- **`cargo xtask diff [--url <base>]`** (classic-roms) diffs the local
  `roms/out/*.rom` size/sha256 against the published `roms.json` — see what
  changed before republishing.

### Smoke test (manual)

Boot a locally-built fixture ROM headless; a clean exit means the asset
rendered → packed → bundled → loaded → drawn without error:

```bash
# classic-roms (inside the classic-assets `nix develop` shell):
CLASSIC_ASSETS_DIR=$PWD/../classic-assets cargo xtask all      # builds roms/out/packtest.rom

# classic-wgl:
CLASSIC_ROM=$PWD/../classic-roms/roms/out/packtest.rom \
  CLASSIC_HEADLESS=1 CLASSIC_FRAMES=60 cargo run -p classic-desktop
```

The `packtest` ROM is a minimal fixture (`corner_building` IsoSprite + a
tilemap), so it exercises the whole pack path without a guest.  Extending this
to a `pixelAtEntity` assertion on `cornerBuilding` needs a `CLASSIC_TEST`
scenario referencing that entity (the hardcoded scenario is demo-specific) —
see §3 for the `pixelAtEntity` semantics and §4 for scenario authoring.

## 11. Captures: `cargo xtask capture`, on the GPU, at a fixed step

Every frame capture, visual review and web smoke test goes through **one
helper**, `cargo xtask capture` (`xtask/src/capture/`), run inside
`nix develop` (which already carries `chromium` and `trunk`).  It exists
because agents kept copying an old `LIBGL_ALWAYS_SOFTWARE=1` recipe: llvmpipe
burns every core and is ~10x slower than the GPU this machine has, and the
SwiftShader web runs were slower still.

### The rules

1. **Use the helper.**  No hand-rolled `CLASSIC_GOLDEN_PNG` env recipes, no
   ad-hoc CDP/Python smoke scripts.  If it lacks a feature, add it there.
2. **Hardware GPU by default.**  Never set `LIBGL_ALWAYS_SOFTWARE`,
   `--use-angle=swiftshader` or `LP_NUM_THREADS` yourself.  Software is for
   CI parity only (reproducing an llvmpipe-only CI failure): pass
   `--software` and **say why in the report**.  The helper falls back to
   software on its own only when there is no `/dev/dri/renderD*` (CI), and it
   **fails** when a software renderer shows up without `--software`.
3. **Fixed dt, unpaced.**  Native captures run synchronous workers with no
   wall-clock pacing: never add `CLASSIC_WORKERS=threaded` to a capture (it
   paces every frame to `--dt` in real time — 3-10x slower — and is not
   deterministic; it is for profiling).  Pick the coarsest `--dt` the
   scenario's frame numbers allow (`rocket`: 0.05, padtest scenarios: 0.1).
4. **Only the frames you need, at the smallest size that answers the
   question.**  Pixels are read back only on the listed `--frames`; the
   default 1280x720 is for layout/UI questions — use `--size 640x360` when you
   only need to see whether a thing is there (on the GPU that saves little,
   4.3 s vs 4.8 s for the lunar capture, as boot dominates; under
   `--software` it is most of the cost).  Read `sheet.jpg` (a JPEG
   contact sheet, at most 1400 px wide), not N full-size PNGs.
5. **Web smoke tests use GPU Chromium with `?fixed_dt=`** (the helper's
   default).  Keep the default 60 fps cap when taking screenshots:
   `--uncapped` (no vsync / frame-rate limit) steps fastest but the
   compositor falls behind and screenshots lag the sim by up to ~1 s.
6. **Never capture while a perf measurement runs** (`cargo xtask bench`,
   `CLASSIC_PERF`, a `bench-compare` A/B): a capture saturates the GPU and a
   core and contaminates the numbers (`bench`'s idle gate retries a
   contaminated run; a hand-run `CLASSIC_PERF` has no gate at all).  Run
   captures one at a time.
7. **Report the renderer string and the capture wall time** — the helper
   prints both (`capture: renderer: …`, `capture: wall …`) and writes them to
   `capture.json`.

### Native

```bash
# lunar boot -> touchdown, then 10 frames (the `rocket` scenario's framing)
cargo xtask capture native --rom rom:lunar --scenario tests/scenarios/rocket.test.json \
  --dt 0.05 --frames 221-230 --out /tmp/rocket
# an unpublished ROM straight from classic-roms
cargo xtask capture native --rom ../classic-roms/roms/out/padtest.rom \
  --rom-dir ../classic-roms/roms/out --scenario /tmp/attack.test.json \
  --dt 0.1 --frames 0-330:30 --out /tmp/attack
```

`--pixel-ratio <r>` renders at a display scale.  `--size` stays the
physical drawable, so `--size 2560x1440 --pixel-ratio 2` is a HiDPI
1280×720-point view.  Natively that is `CLASSIC_PIXEL_RATIO`; on the web it
is the emulated `devicePixelRatio`, with a CSS window of `size / r`
(`--query pixel_ratio=2` pins the UI scale through the page instead: at
the default dpr 1 a `--size 2560x1440` window is then a 1280×720-point
view rendering the same layout, pixel-identical to the `--pixel-ratio 2`
run).  Scenario and `--pixel-ratio` `click` coordinates stay in logical
points; web `click` / `move` steps are CSS pixels, so under a
`?pixel_ratio=` pin they are logical × UI scale / dpr.  Note: the demo inspector
(`Backquote`) pauses the simulation, and the pause also skips the
`CLASSIC_TEST` runner.  Scenario steps scheduled while it is open never
run, so drive inspector clicks with a web `click` step.

`--frames` takes lists, ranges and steps (`7,15,22`, `221-230`, `0-300:30`);
the run stops after the last one.  `--no-ui` drops the dev UI, `--env K=V`
passes anything else, `--bin` reuses a built binary.  Outputs: `frame_*.png`,
`sheet.jpg`, `run.log`, `capture.json`.

### Web

```bash
cargo xtask capture web --rom rom:lunar --dt 0.05 --script /tmp/lunar.script --out /tmp/web
```

With no `--dist` it runs `trunk build --release` itself; with `--roms <dir>`
(a classic-roms `roms/out`, `roms.json` included) every
`https://classic-roms.com/<file>` the page requests is answered from that dir
when the file is there, and `--rom roms/<name>.rom` boots a ROM from it by
relative URL.  The page loads with `?fixed_dt=<dt>&loader=visual&boot_log=1`
(the loading screen a player sees, its boot events mirrored to the console)
(`--query k=v` adds or overrides parameters).  A script is one step per line;
a `#` at the start of a line or after a space starts a comment (inside a
token, as in `querySelector('#hud')`, it is text; `\#` writes a literal one
after a space):

```text
wait-log classic-demo initialized 120   # a console line containing the text (| = or)
wait-log rocket down 180
wait-frames 10                          # rendered frames, counted in the page
click 1028 428                          # move, press, release, two frames apart
key d KeyD 30                           # hold for 30 frames (`0.8s`: 0.8 s of wall time)
key-down Shift ShiftLeft                # press only (hold a modifier) ...
key G KeyG 2                            # ... so this is Shift+G (the perf graph) ...
key-up Shift ShiftLeft                  # ... and release
move 760 600
wheel 640 360 -120
sleep 1.5
eval document.title                     # any JS expression; its value lands in console.log
throttle 6                              # CDP CPU throttling: a 6x slower device
shot td01                               # -> td01.png, a tile on sheet.jpg
```

A wait (`sleep`, a `wait-log` timeout, a `key` hold in seconds, `--timeout`)
is 0 to 86400 seconds; anything else is a script error.

The run fails on any console `error:` / exception / `boot failed` / panic
(a static host's `favicon.ico` 404 is always allowed; `--allow-error <regex>`
allows others, never a panic it does not match), and every console line
lands in `console.log`.  It also prints the page's `.js` / `.wasm` bundle
(`capture: bundle:`, hashed trunk names), so a report names the build it
tested.

### Live sites (`--url`)

The deployed site (or any other host) is smoke-tested with the same helper,
never an ad-hoc CDP script:

```bash
cargo xtask capture web --url 'https://guilledk.github.io/?rom=lunar' \
  --size 1400x900 --script /tmp/attack.script --out /tmp/live
cargo xtask capture web --url 'https://guilledk.github.io/?rom=lunar' \
  --step 'throttle 4' --script /tmp/touchdown.script --out /tmp/live_t4
```

- No build and no server: the helper opens `<base>` with the query rebuilt —
  defaults `rom`, `loader=visual`, `boot_log=1`, then the base's own query
  (`?rom=lunar` wins over the default ROM), then an explicit `--rom`, then
  `--query`.
- **Real time by default**, as players run: no `fixed_dt` unless `--dt` is
  given (`--realtime` drops it for a local dist too).  Script waits are
  therefore wall-clock: prefer `wait-log` on a guest log line over
  `wait-frames`, and hold keys in seconds (`key d KeyD 0.8s`) so a camera
  pan covers the same distance at any frame rate or `throttle`.
- `--roms <dir>` still works: the page's `classic-roms.com` fetches are
  answered from it (`net: local …` in `console.log`), so a deployed build can
  boot an unpublished ROM set.  A relative `--rom roms/<name>.rom` does not:
  there is no local server behind a remote base.
- Same script steps, `throttle`, failure detection, renderer check and
  report as a local run.

Measured (2026-10-29, live site): lunar boot to touchdown 21.3 s (26.4 s at
`throttle 4`); select the EMRLV, arm "Attack area" and fire, 50.1 s (54.6 s
at `throttle 4`); zero console errors.

### Measured on this machine (AMD Radeon 680M, Mesa 26.2.3; 2026-10-28)

Same captures in each mode: lunar boot -> touchdown + 10 frames at 1280x720
(native: `rocket` scenario, dt 0.05, frames 221-230; web: 10 shots after
the touchdown log) and the padtest EMRLV attack (native: 331 frames at dt
0.1, 15 frames; web: select, arm, fire, 15 shots).  CPU is user + system
over all processes.

| Mode | lunar wall | lunar CPU | padtest wall | padtest CPU |
|---|---|---|---|---|
| native, `LIBGL_ALWAYS_SOFTWARE=1` (llvmpipe, all cores) | 47.0 s | 422 s | 35.0 s | 312 s |
| native, llvmpipe `LP_NUM_THREADS=0` (CI parity) | 222.7 s | 222 s | — | — |
| native, GPU, `CLASSIC_WORKERS=threaded` (paced) | 14.6 s | 4.6 s | 36.0 s | 4.0 s |
| native, GPU, fixed dt, unpaced (`capture native`) | **4.8 s** | 4.5 s | **3.8 s** | 3.6 s |
| web, SwiftShader, real time | 123.5 s | 1528 s | 84.1 s | 974 s |
| web, GPU (ANGLE Vulkan), real time | 21.6 s | 15.6 s | 40.3 s | 21.4 s |
| web, GPU, `?fixed_dt=` (`capture web`) | **14.9 s** | 12.7 s | **15.8 s** | 12.2 s |
| web, GPU, `?fixed_dt=`, `--uncapped` | 9.2 s | 11.8 s | — | — |

Native GPU time is ~80% boot (ROM decode + transcode + guest compile): the
231 frames themselves take about a second.  The retired ad-hoc CDP smoke
script on SwiftShader took 92.5 s / 1034 CPU-s for a single screenshot.

The CI golden job's five steps (debug binary, the same env as
`.github/workflows/ci.yml`) produce byte-identical results on the GPU and
under llvmpipe — the same trace diffs and the same sampled pixel colours —
in 60 s instead of 352 s (`rocket` alone: 20 s vs 229 s).  So run gates on
the GPU locally; llvmpipe is only for what CI alone shows.

### Chromium on NixOS

The validated flags (the helper's `GPU_FLAGS`):
`--headless=new --enable-gpu --ignore-gpu-blocklist --use-angle=vulkan
--enable-features=Vulkan` (+ `--disable-gpu-vsync --disable-frame-rate-limit`
under `--uncapped`), giving
`ANGLE (AMD, Vulkan 1.4.354 (AMD Radeon 680M (RADV REMBRANDT) …), radv)`.
No `LD_LIBRARY_PATH` / `VK_ICD_FILENAMES` tweak is needed: the NixOS
chromium wrapper finds `/run/opengl-driver`.  What does not work here:

- **Plain `--headless=new`** (no GPU flags) silently gives SwiftShader.
- **`--use-gl=egl`**: "Requested GL implementation (gl=egl-gles2,angle=none)
  not found" — no WebGL2 at all.
- **`--use-angle=gl-egl`** (radeonsi through ANGLE's GLES backend): WebGL2
  comes up, but the engine's boot panics with `compile shader: "link
  failed: "`.  `--use-angle=gl` (desktop GL) reports radeonsi too but was not
  carried further; Vulkan is the supported backend.
- **The visual loader race (fixed in #195).**  Before #195 the visual loader
  (`?loader=visual`, the page default) could panic `texture
  'lunar-common::lunar-common_atlas_2' not found` in
  `draw_shadow_sprite_batches`: the boot spawns the scene before its `.basis`
  sheets land, and a loader frame between the two drew it.  The loader now
  hides the scene (`Engine::world_hidden`) and every draw path skips a
  missing texture instead of panicking, so the helper defaults to the
  visual loader again, matching players.
