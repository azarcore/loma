<div align="center">

<img src="crates/loma-web/icons/icon-192.png" width="96" alt="Loma" />

# Loma

### Plan your garden and home to the centimetre. See it in 3D, in real sunlight. Look after it, season after season.

A free garden planner that runs in your browser, installs like an app and keeps working with no signal.<br />
No account, no server, no tracking — your designs stay on your device.

[![Open the app](https://img.shields.io/badge/Open_the_app-azarcore.github.io%2Floma-2f8a55?style=for-the-badge)](https://azarcore.github.io/loma/)

[![Licence: Apache 2.0](https://img.shields.io/badge/licence-Apache_2.0-blue)](LICENSE)
![Built with Rust](https://img.shields.io/badge/built_with-Rust-b7410e)
![WebAssembly](https://img.shields.io/badge/runs_on-WebAssembly-654ff0)
![Works offline](https://img.shields.io/badge/works-offline-2f8a55)
![No account](https://img.shields.io/badge/account-not_needed-2f8a55)

[Features](#features) · [Try it](#try-it-in-a-minute) · [FAQ](#faq) · [Run it yourself](#run-it-yourself) · [Contributing](#contributing)

</div>

<br />

<p align="center"><img src="docs/screenshots/hero.png" alt="Loma's design view on a computer, and the This week list of garden jobs on a phone" /></p>

<br />

Most garden planners stop the day you finish drawing. Loma keeps going. Draw the plot, beds, paths and plants at real
scale — and the house beside them, room by room — check the result in 3D under the real sun for where you live, and print
a shopping list. Then switch to **Care**, where every plant has its own card — health, notes, photos, a history of what
was done — and a care calendar tells you what needs doing this week.

<table>
<tr>
<td width="33%" valign="top">

**📐 Plan it**<br />
Real measurements, 94 plants with true full-grown sizes, smart guides, templates — and the house, with rooms and furniture.

</td>
<td width="33%" valign="top">

**🌳 See it**<br />
Walk around it in 3D in real sunlight, map sun and shade, print it to scale, get a priced list of everything it needs.

</td>
<td width="33%" valign="top">

**🌱 Keep it**<br />
Log every job, track plant health, follow spray labels, get reminded when things are due.

</td>
</tr>
</table>

## Try it in a minute

1. **[Open Loma](https://azarcore.github.io/loma/)** and pick a template — *Cottage garden* is a good start — or a blank plot.
2. **Draw.** Press <kbd>B</kbd> for a bed, <kbd>/</kbd> to find a plant, then click to place it. Everything snaps and
   measures as you go.
3. Press <kbd>3</kbd> to see it in **3D**.
4. Switch to **House** in the top bar to draw walls and watch the rooms appear, add doors and windows, and furnish them.
5. Switch to **Care**, tap a plant and **log a job**, or set up one that repeats.
6. On your phone, choose **Add to Home Screen** (iPhone) or **Install** (Android) to keep it with you in the garden.

## Features

### Design at real scale

<table>
<tr>
<td width="46%" valign="top">

- **Everything a garden is made of:** plot boundary, beds (free-form, curved or rectangular), lawn, paving, gravel,
  water, paths, fences, walls, hedges and structures — sheds, greenhouses, pergolas, raised beds, furniture.
- **94 plants in a searchable catalog** — trees, fruit and nut trees, shrubs, perennials, grasses, climbers,
  vegetables and herbs — each at its real full-grown spread and height. Search by common or botanical name
  (*malus*, *pomegranate*), or add your own plants.
- **A plan that reads like a landscape architect's:** each kind of plant has its own symbol, and names and areas are
  written on the plan, on screen, in print and in exported pictures. Switch them off with **Names** in the bar at the bottom.
- **Precision tools:** type a length, angle, width or depth while you draw; smart guides that align and evenly space things, snapping to grid and objects, exact edge
  lengths and corner angles, curved edges, point editing, dimension lines and a measure tool.
- **Layers** to hide and lock, arrange front to back, and **undo** for everything.
- **Trace over a photo or survey** and set its scale from one known distance.
- **Metric or imperial**, switchable at any time.

</td>
<td width="54%" valign="top">

<img src="docs/screenshots/catalog.png" alt="Searching the plant catalog for apple" />

<img src="docs/screenshots/typed-size.png" alt="Typing a bed 2.4 m wide and 1.2 m deep while drawing it" />

</td>
</tr>
</table>

### Plan the house too

The **Garden | House | Care** switch at the top picks what you're working on. In House the garden stays on the plan,
faded, and the house stays in Garden the same way, so they always line up and share the same sun.

<img src="docs/screenshots/rooms.png" alt="A furnished house plan in House mode: six rooms made from their walls, each with its name and floor area" />

- **Walls** with real thickness and height — outside and interior walls that join cleanly at any angle and at
  T-junctions, on the plan and in 3D. Each straight piece is a wall of its own with its own length and thickness: drag a
  wall or a corner and the walls it meets follow, or double-click a wall to pick every wall joined to it.
- **Doors and windows** that sit in a wall and slide along it: single, double or sliding doors with their swing shown,
  windows with sill and head heights. In 3D you look through the glass, and doors stand open the way you drew them.
- **Rooms made from walls:** close a loop of walls and the room is there, filled to the inside faces with its name and
  floor area. Add an inner wall and it becomes two; take the wall away and they are one again. Move a wall and its rooms
  and the inner walls that end on it follow. Pick a floor finish for each, or click inside the walls to fill an empty one.
- **Floors:** add a floor above and it starts with the outer walls of the one below. Each floor is drawn on its own, with
  the walls below as faint lines to line up with, and has its own ceiling height. In 3D they stand on each other, and you
  can take off the roof and look into any of them.
- **Stairs:** straight, L- or U-shaped. Put them against a wall or in a corner and drag to choose which way they go up.
  Loma works out how many steps it takes to reach the next floor, says when they are steep, and leaves an opening for
  them in the floor above: on the plan, in the floor areas and in 3D.
- **Roofs:** click a house and it has one, L-shaped houses and lower wings included. Gable, hip, single slope or flat;
  tiles, slate, metal or felt; any pitch and overhang. Pieces run into each other with clean valleys, follow when you
  move a wall, and show dashed on the plan. Loma works out how high the ridge is and how much roof there is to cover.
- **Furniture at real sizes** — beds, sofas, tables, chairs, wardrobes, kitchen units, bath, shower and more — each with
  a plan symbol you can recognise, to place, resize and rotate. In 3D a sofa has its cushions, a bed its pillows and a
  kitchen its worktop, at the size and in the colour you gave them.
- The **garden list** gains a house section: rooms with their floor and area, flooring by finish, wall lengths, doors,
  windows, stairs, roof area by covering and furniture.

### Sun and shade

- **Set north and your location** and the 3D view lights the garden with the real sun for any date and time — sunrise,
  sunset and shadows included — in your garden's own time zone (or yours).
- The **sun map** tints the plan by hours of direct sun — full sun, part sun, shade — over the growing season or on one
  day, with the house and its roof, walls, hedges and trees casting their shadows. Point anywhere to read its hours.

### Start from a template, see it in 3D

<p><img src="docs/screenshots/templates.png" width="49%" alt="The template chooser: blank, small back garden, front garden, cottage garden, vegetable plot and courtyard" />
<img src="docs/screenshots/3d.png" width="49%" alt="A cottage garden in the 3D view" /></p>

Five ready-made gardens to adapt, or a blank plot. The **3D view** shows them the way they'll look: plants at their
full-grown size with real leaves, flowers and fruit in the colours of your plan, light falling through the trees, grass,
gravel, stone and wood underfoot, and a sky that follows the time of day. Sheds, greenhouses, pergolas and raised beds
stand among them, and the house shows its roof, windows, doors, stairs and furniture. Orbit, pan and zoom with mouse or touch.
It downloads only when you open it, so the app itself stays quick to load.

<img src="docs/screenshots/3d-house.png" alt="A furnished house in the 3D view from above: living room, kitchen, hall, bedroom, bathroom and study, with glass in the windows and the doors open" />

<img src="docs/screenshots/3d-roof.png" alt="The same house in the 3D view with a tiled gable roof on it" />

### From plan to shopping list

<table>
<tr>
<td width="54%" valign="top">

<img src="docs/screenshots/list.png" alt="The garden list with plants, areas, lengths and prices" />

</td>
<td width="46%" valign="top">

- **The garden list** counts what your design needs: plants by kind, areas in m² or ft², gravel by volume, fence,
  wall and hedge lengths, structures.
- **Add your own prices** in any currency and get a running total. Prices stay right when you switch units.
- **Export CSV** for a spreadsheet, or **print** a tidy shopping list for the garden centre.
- **Print the plan to scale** — on one page, or tiled across several with trim marks so the pieces line up — and
  export **SVG** or **PNG**. In colour, or as a clean **black-line** plan.
- Add a **plant key**: short codes on the plan, and a list of every kind with its symbol, count and width.

</td>
</tr>
</table>

<img src="docs/screenshots/black-line.png" alt="A cottage garden as a black-line plan, with plant codes and the plant key below it" />

### Look after every plant

<p><img src="docs/screenshots/garden-mode.png" alt="Care: the This week list on the left and a shrub rose's card on the right" /></p>

**Care** locks the layout so nothing moves by accident, and turns every plant and hedge into a card:

- **Health** — healthy, watch, sick or gone — shown as rings on the plan, so problems stand out.
- **Notes and dated photos** for each plant.
- **A log of jobs** — sprayed, fed, pruned, watered, harvested, planted — for one plant or many at once.
- **A products library** where you copy intervals from the label: days before harvest, days between applications,
  most applications a year. Loma shows when each plant is **safe to harvest** and warns when a spray goes against
  the label. It never makes intervals up.
- **A care calendar:** jobs that repeat for one plant, a kind (*every apple*) or a category (*all fruit trees*) —
  every so many days or weeks, or once a year, optionally only in certain months. **This week** lists what's
  overdue, due and coming up, with **Done** and **Skip**.

### In your pocket

<table>
<tr>
<td width="38%" valign="top">

<img src="docs/screenshots/phone-week.png" alt="The This week list on a phone" />

</td>
<td width="62%" valign="top">

- **Install it** from the browser on iPhone, Android or desktop. It opens full screen with its own icon.
- **Works offline** once it has loaded — handy at the far end of the garden.
- **Reminders without a server:**
  - a *"2 garden jobs due today"* banner when you open it,
  - a due count on the app icon,
  - a daily notification on Android,
  - **Add to calendar** puts the next 60 days of jobs, with reminders, into your phone's own calendar.
- **Touch-friendly:** named tools along the bottom, tap to select, drag to pan, and orbit, pan and pinch-zoom in 3D.
- **Quiet updates:** new versions arrive the next time you open the app, never in the middle of what you're doing.

<img src="docs/screenshots/phone-plan.png" width="70%" alt="Health rings and due-job dots on the plan on a phone" />

</td>
</tr>
</table>

### Sensors and switches on the plan

Loma works on its own. If you want sensors and switches, a **Loma Hub** at home — one Docker install on a Raspberry Pi
or Linux computer — talks to Wi-Fi devices (Shelly, Tasmota, ESPHome). Loma shows sensors live on the plan where they
really are, with a day or a week of history, and switches **valves, plugs and lights** from the plan, the Devices panel
or the device's details. Valves always water for a set time and the Hub closes them when it's up — even if your phone
loses signal — with the device's own off-timer as a backup where it has one; every switch keeps a history of who
switched it. Pairing is a QR code; reaching it from away goes through your own free
[Tailscale](https://tailscale.com) network, so nothing about your home passes through anyone else's server.

**Automations** run on the Hub, so they work with your phone off: water at 6:00 on weekdays, water a bed when its
soil is dry (resting between waterings, only in the morning if you like), or switch the porch light on at sunset and
off at 23:00, in your garden's own time zone. Each shows when it runs next and what happened last; one switch pauses
them all for rain or holidays. A sensor automation that waters three times without the soil getting wetter pauses
itself and says why. The Hub has demo sensors, a demo valve, a demo light and two example automations for trying it
without hardware.

Set it up with the [guide](https://azarcore.github.io/loma/hub/), or start it straight away on a Linux computer or
Raspberry Pi with Docker:

```bash
docker run -d --name loma-hub --restart unless-stopped --network host -v loma-hub:/data ghcr.io/azarcore/loma-hub:latest
```

Then open its page at port 7811 of that computer's home-network address. Automations like "water when dry", and a
ready-made Raspberry Pi card, come next.

<details>
<summary><b>Keyboard shortcuts</b></summary>

<br />

| Key | Tool | | Key | Tool |
| --- | --- | --- | --- | --- |
| <kbd>V</kbd> | Select | | <kbd>F</kbd> | Fence |
| <kbd>K</kbd> | Plot boundary | | <kbd>W</kbd> | Wall |
| <kbd>B</kbd> | Bed | | <kbd>H</kbd> | Hedge |
| <kbd>R</kbd> | Rectangular bed | | <kbd>S</kbd> | Structure |
| <kbd>E</kbd> | Lawn | | <kbd>G</kbd> | Plant |
| <kbd>A</kbd> | Paving | | <kbd>T</kbd> | Text |
| <kbd>X</kbd> | Gravel | | <kbd>D</kbd> | Dimension |
| <kbd>O</kbd> | Water | | <kbd>M</kbd> | Measure |
| <kbd>P</kbd> | Path | | | |

In **House**: <kbd>W</kbd> house wall, <kbd>I</kbd> interior wall, <kbd>O</kbd> door, <kbd>N</kbd> window,
<kbd>R</kbd> room, <kbd>F</kbd> fill room, <kbd>S</kbd> stairs, <kbd>P</kbd> roof; <kbd>V</kbd>, <kbd>T</kbd>, <kbd>D</kbd> and <kbd>M</kbd> as above.

| Key | Does |
| --- | --- |
| <kbd>/</kbd> | Search the plant catalog |
| <kbd>3</kbd> | Open the 3D view |
| <kbd>Ctrl</kbd>/<kbd>⌘</kbd> + <kbd>Z</kbd> | Undo (add <kbd>Shift</kbd> to redo, or use <kbd>Ctrl</kbd> + <kbd>Y</kbd>) |
| <kbd>Ctrl</kbd>/<kbd>⌘</kbd> + <kbd>D</kbd> | Duplicate the selection |
| <kbd>Delete</kbd> | Delete the selection |
| <kbd>Enter</kbd> | Finish the shape you're drawing |
| <kbd>Esc</kbd> | Cancel the current step |
| <kbd>Space</kbd> + drag | Pan the plan |

</details>

## Your data stays yours

- Designs, photos and settings live **in your browser, on your device**. There's no account, no server and no
  analytics; nothing you draw or write is uploaded.
- To move a design to another device — or keep a backup — use **Download .loma.json** in *My designs*, then
  **Import** it on the other side.
- Photos stay on the device where you took them; they aren't included in exported designs.
- The only outside request is the typeface (Onest), loaded from Google Fonts.
- With a **Loma Hub**, sensor readings stay on the Hub in your home. Loma talks to it directly — at home or away,
  through your own Tailscale network — and the Hub's pairing key never goes into your design files.

## FAQ

<details>
<summary><b>Is it free?</b></summary>

Yes. Loma is free to use and open source under the Apache 2.0 licence.
</details>

<details>
<summary><b>Will I lose my designs if I clear my browser?</b></summary>

Yes — clearing a site's data in the browser removes what's stored there. Download your designs as `.loma.json` from
time to time; they import back in seconds.
</details>

<details>
<summary><b>Do reminders work on iPhone?</b></summary>

iPhone doesn't let web apps run in the background, so there's no daily notification. Use **Add to calendar** in the
This week card: your jobs land in the Calendar app with their own reminders. The due count on the app icon works on
iOS 16.4 and later once the app is on your Home Screen.
</details>

<details>
<summary><b>Where do the spray and harvest intervals come from?</b></summary>

From you. You copy them from each product's label into the products library. Loma uses them to work out safe dates
and warnings, and never guesses or supplies intervals of its own.
</details>

<details>
<summary><b>Can I use it for things other than gardens?</b></summary>

Yes — switch to **House** to plan rooms, doors, windows, stairs, roofs and furniture, on the same plan as the garden so the sun and
shadows line up, one floor or several.
</details>

## Where it's heading

**Done**

- [x] Real-scale plan editor with smart guides, layers and precision editing
- [x] Plant catalog, custom plants and templates
- [x] 3D view, printing to scale, SVG/PNG export
- [x] Garden list with prices and CSV
- [x] Care: plant cards, health, job log, photos, products and safe dates
- [x] Care calendar with repeating jobs
- [x] Installable, offline, reminders
- [x] North, location and the real sun in 3D; sun map; garden time zone
- [x] Rooms and furniture: plan the house as well as the garden
- [x] Loma Hub, part 1: sensors on the plan ([`ghcr.io/azarcore/loma-hub`](https://github.com/azarcore/loma/pkgs/container/loma-hub))

**Ideas for next**

- [x] Loma Hub, part 2: switch valves, plugs and lights, with Hub-run watering timers
- [x] Loma Hub, part 3: automations at set times, from sensors, or with the sun
- [ ] Loma Hub: a ready-made Raspberry Pi image
- [x] More than one storey: draw a house floor by floor
- [x] Stairs between the floors: straight, L or U
- [x] Roofs: gable, hip, single slope and flat
- [ ] More plants, and plant information beyond size
- [ ] Optional sync between your devices
- [ ] More languages

## Run it yourself

You'll need stable Rust (2024 edition), the WebAssembly target, [Trunk](https://trunkrs.dev) and the
`wasm-bindgen` command-line tool at the version pinned in `Cargo.lock` (it builds the 3D bundle):

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk --version 0.22.2
cargo install wasm-bindgen-cli --version 0.2.130
```

Run the app with live reload at http://localhost:8080:

```bash
cd crates/loma-web
trunk serve
```

Test, and build the installable app into `crates/loma-web/dist`:

```bash
cargo test --workspace
trunk build --release
```

The offline cache is only switched on in release builds, so development keeps live reload.
`scripts/publish.sh` builds a release from the current commit and pushes it to the `gh-pages` branch, which GitHub
Pages serves (`--dry-run` stops before the push).

### The Loma Hub

Releases are built by GitHub Actions and published to `ghcr.io/azarcore/loma-hub` when a `hub-v<version>` tag matching
`hub/VERSION` is pushed. To build and run your own from the repository root, then open its page at
http://localhost:7811:

```bash
docker build -t loma-hub -f hub/Dockerfile .
docker run -d --name loma-hub -p 7811:7811 -p 1883:1883 -e LOMA_HOST=localhost -v loma-hub:/data loma-hub
```

On Linux, use `--network host` instead of the `-p` and `-e` options so sensors on your Wi-Fi can reach it, and open the
page at the computer's home-network address: the Hub refuses `localhost` there, because Tailscale visitors arrive the
same way.
`scripts/hub-smoke.sh` builds the image and checks it end to end (pairing, demo and device readings, logins,
restarts).

### How it's put together

| Crate | What it does |
| --- | --- |
| [`loma-core`](crates/loma-core) | The design model, geometry, undoable commands, calendar dates and the file format. No UI. |
| [`loma-editor`](crates/loma-editor) | Everything the editor does, independent of the browser: tools, selection, smart guides, the catalog, the garden list, care rules and the calendar. |
| [`loma-scene`](crates/loma-scene) | Turns a design into 3D geometry. |
| [`loma-3d`](crates/loma-3d) | The [Bevy](https://bevyengine.org) 3D viewer, a separate bundle that loads only when you open 3D. |
| [`loma-web`](crates/loma-web) | The app: [Leptos](https://leptos.dev) interface, SVG plan, storage, printing, the offline service worker, reminders and the Hub connection. |
| [`loma-hub`](crates/loma-hub) | The Loma Hub program: pairing, devices, sensor history and the API Loma talks to. Ships in the container built from [`hub/`](hub) with Node-RED, Mosquitto and Tailscale. |

The browser layer is kept thin on purpose. Geometry, undo, label rules, due dates, calendar files and the list maths
all live in plain Rust crates and are covered by fast native tests.

## Contributing

Ideas, bug reports and pull requests are welcome. Please open an issue first for anything large, so we can agree on
the approach.

Before sending a change:

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p loma-web --target wasm32-unknown-unknown -- -D warnings
```

If you touch saving, opening or importing, also run the browser checks (they need [Playwright](https://playwright.dev)
and use an empty profile of their own):

```bash
cd crates/loma-web && trunk build --release && cd ../..
node scripts/save-check.js
```

New behaviour should come with a test in the crate that owns it — usually `loma-core` or `loma-editor`, where the
logic lives. All user-facing text is in `crates/loma-editor/src/strings.rs`.

## Licence

Copyright © 2026 azarcore

Licensed under the [Apache License, Version 2.0](LICENSE). You may use, change and share Loma — including in your
own products — as long as you keep the copyright notice and the licence, and note any changes you make. It comes
**without any warranty**; see the [licence](LICENSE) for the details.
