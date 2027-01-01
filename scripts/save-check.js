// Checks, in a real browser, that saving and importing never lose work, and a
// few things that only show there (live device readings, the phone layout).
// Needs Playwright (npm i -D playwright, or point PLAYWRIGHT at a copy) and a
// built app:   trunk build --release && node scripts/save-check.js
// Uses its own empty browser profiles, never yours.
//   CHROMIUM=/path/to/browser   use this browser instead of Playwright's own
//   DIST=/path/to/dist          check another build
//   node scripts/save-check.js import tabs     run only some checks
const fs = require("fs");
const http = require("http");
const os = require("os");
const path = require("path");
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");

const DIST = process.env.DIST || path.join(__dirname, "../crates/loma-web/dist");
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm" };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let base;

const ID = "8716c3d4-3c67-4bed-978b-966ddd620ae6";
/** A small valid design file. */
function design(name = "Test") {
  const file = JSON.parse(fs.readFileSync(path.join(__dirname, "../crates/loma-core/tests/fixtures/house_v6.loma.json"), "utf8"));
  return JSON.stringify({ ...file, id: ID, name });
}

/** Every stored design: name, id and number of objects. */
const stored = (page) =>
  page.evaluate(
    () =>
      new Promise((res, rej) => {
        const open = indexedDB.open("loma");
        open.onerror = () => rej(open.error);
        open.onsuccess = () => {
          const db = open.result;
          const all = db.transaction("designs").objectStore("designs").getAll();
          all.onsuccess = () => {
            db.close();
            res(all.result.map((r) => ({ id: r.id, name: r.name, objects: JSON.parse(r.json).objects.length })));
          };
        };
      }),
  );

async function until(what, f, ms = 8000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v) return v;
    if (Date.now() > end) throw new Error(`waited too long for: ${what}`);
    await sleep(40);
  }
}
const check = (what, ok, seen) => {
  if (!ok) throw new Error(`${what}; saw ${JSON.stringify(seen)}`);
};

async function visit(context, before) {
  const page = await context.newPage();
  if (before) await page.addInitScript(before);
  await page.goto(base);
  await page.waitForSelector("svg.plan");
  if (!before) await sleep(500);
  return page;
}
const title = (page) => page.locator(".design-title-text").innerText();
const status = (page) => page.locator(".save-status").getAttribute("data-status");
const panel = async (page) => {
  if (!(await page.locator("#design-name").count())) await page.locator(".design-btn").click();
};
async function rename(page, name) {
  await panel(page);
  await page.locator("#design-name").fill(name);
  await page.locator("#design-name").press("Tab");
}
async function drop(page, text) {
  await page.evaluate((text) => {
    const data = new DataTransfer();
    data.items.add(new File([text], "x.loma.json", { type: "application/json" }));
    document.querySelector("svg.plan").dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: data }));
  }, text);
  await until("the dropped design to open", async () => (await stored(page)).some((d) => d.id === ID));
  await sleep(200);
}
async function drawBed(page) {
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Garden", exact: true }).first().click();
  await page.keyboard.press("r");
  await page.mouse.move(500, 300);
  await page.mouse.down();
  await page.mouse.move(700, 450, { steps: 4 });
  await page.mouse.up();
}
const saved = (page) => until("Saved", async () => (await status(page)) === "saved");
const settled = async (page) => (await sleep(1300), await saved(page));

/** Store a record as it is, the way an older version of Loma could have. */
const put = (page, record) =>
  page.evaluate(
    (record) =>
      new Promise((res, rej) => {
        const open = indexedDB.open("loma");
        open.onerror = () => rej(open.error);
        open.onsuccess = () => {
          const tx = open.result.transaction("designs", "readwrite");
          tx.objectStore("designs").put(record);
          tx.oncomplete = () => (open.result.close(), res());
        };
      }),
    record,
  );
/** `design()` with a round bed `mm` across. */
function withBed(mm, name, id = ID) {
  const file = JSON.parse(design(name));
  const at = (x) => ({ x, y: 0 });
  const half = (to) => ({ type: "arc", to: at(to), sweep: Math.PI });
  const shape = { start: at(mm), segments: [half(0), half(mm)], closed: true, hint: null };
  const bed = { ...file.objects[0], id: "aaaaaaaa-3c67-4bed-978b-966ddd620ae6", name: "Bed", storey: undefined, kind: { type: "area", area_type: "bed", shape } };
  return JSON.stringify({ ...file, id, objects: [...file.objects, bed] });
}

const PHONE = { width: 390, height: 844 };
/** Phones down to the smallest, some with the browser's own bars showing. */
const PHONES = [PHONE, { width: 375, height: 553 }, { width: 320, height: 568 }];
const onPhone = (context, viewport = PHONE) =>
  context.browser().newContext({ viewport, hasTouch: true, isMobile: true, serviceWorkers: "block" });
/** Opens the 10 × 6 m garden that comes with Loma. */
async function smallGarden(context) {
  context.setDefaultTimeout(8000);
  const page = await visit(context);
  await page.getByRole("button", { name: "Start from a template" }).click();
  await page.locator(".template-tile", { hasText: "Small back garden" }).click();
  await until("the garden to open", async () => (await title(page)) === "Small back garden");
  await sleep(300);
  return page;
}
/** That garden's plot on the page, the plan's own box and what is in its middle (mm). */
const plot = (page) =>
  page.evaluate(() => {
    const svg = document.querySelector("svg.plan");
    const { left, top, right, bottom } = svg.getBoundingClientRect();
    const m = svg.querySelector(".plan-content").getScreenCTM();
    const zoom = m.a;
    const at = { left: m.e, top: m.f, right: m.a * 10000 + m.e, bottom: m.d * 6000 + m.f };
    const middle = { x: ((left + right) / 2 - m.e) / m.a, y: ((top + bottom) / 2 - m.f) / m.d };
    return { at, plan: { left, top, right, bottom }, middle, zoom };
  });
const within = (a, b) => a.left >= b.left - 1 && a.top >= b.top - 1 && a.right <= b.right + 1 && a.bottom <= b.bottom + 1;
const still = (a, b) => ["left", "top", "right", "bottom"].every((k) => Math.abs(a.at[k] - b.at[k]) < 1);
async function sized(page, width, height) {
  await page.setViewportSize({ width, height });
  await sleep(300);
  // a busy computer can be slower than that to lay the page out
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  return plot(page);
}
/** Longer than the plan waits before it slides what was picked into view. */
const SETTLED = 900;
/** Click a point of the design (mm). */
async function pick(page, x, y) {
  const { at, zoom } = await plot(page);
  await page.mouse.click(at.left + x * zoom, at.top + y * zoom);
  await page.waitForSelector(".inspector");
  await sleep(200);
}
/** Drag the plan by hand, with Space held. */
async function pan(page, dx, dy) {
  const { plan } = await plot(page);
  const [x, y] = [(plan.left + plan.right) / 2, (plan.top + plan.bottom) / 2];
  await page.keyboard.down(" ");
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.up(" ");
  await sleep(100);
}

/** A page to look at 3D in: one on a phone, for the lighter settings, as this browser may have no graphics chip. */
async function in3d(context) {
  const phone = await context.browser().newContext({ viewport: { width: 1360, height: 830 }, hasTouch: true, isMobile: true, serviceWorkers: "block" });
  phone.setDefaultTimeout(60000);
  const page = await visit(phone);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.setViewportSize({ width: 800, height: 600 });
  const opened = async () => {
    await page.locator(".view3d-close").waitFor();
    await until("3D to open", () => page.evaluate(() => !document.querySelector(".view3d-status")), 60000);
  };
  const close = () => page.locator(".view3d-close").click();
  const isReady = () => page.evaluate(async () => (window.is3d ??= await import(new URL("loma3d/loma_3d.js", document.baseURI))).is_settled());
  const ready = () => until("3D to settle", isReady, 60000);
  /** Average colour, and how many colours, of a part of the picture (shares of its size). */
  const look = async (x, y, w, h) => {
    await sleep(300);
    const png = (await page.locator("#loma-3d").screenshot()).toString("base64");
    return page.evaluate(
      async ([png, x, y, w, h]) => {
        const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
        const c = new OffscreenCanvas(image.width, image.height).getContext("2d");
        c.drawImage(image, 0, 0);
        const [W, H] = [image.width, image.height];
        const px = c.getImageData(x * W, y * H, Math.max(1, w * W), Math.max(1, h * H)).data;
        const sum = [0, 0, 0];
        const colours = new Set();
        for (let i = 0; i < px.length; i += 4) {
          for (const k of [0, 1, 2]) sum[k] += px[i + k];
          colours.add(px[i] * 65536 + px[i + 1] * 256 + px[i + 2]);
        }
        const light = [];
        let purple = 0;
        for (let i = 0; i < px.length; i += 4) {
          light.push(px[i] + px[i + 1] + px[i + 2]);
          if (px[i + 2] > px[i + 1] + 12 && px[i] > px[i + 1] + 4) purple++;
        }
        light.sort((a, b) => a - b);
        const n = light.length;
        // `dark` and `light`: how bright its darkest and brightest tenth are
        return { mean: sum.map((v) => v / n), colours: colours.size, purple: purple / n, dark: light[Math.floor(n / 10)], light: light[Math.floor(n * 0.9)] };
      },
      [png, x, y, w, h],
    );
  };
  const at = async (minute) => {
    await page.locator(".view3d input[type=range]").first().evaluate((el, v) => ((el.value = v), el.dispatchEvent(new Event("input", { bubbles: true }))), minute);
    await ready();
  };
  /** The part of the picture that shows a place (metres) in a design of 8 by 8 m, `size` metres across. */
  const around = async (x, y, z, size) => {
    const box = await page.locator("#loma-3d").boundingBox();
    const [far, up] = [1.2 * Math.hypot(8, 8), 0.6];
    const [dx, dy, dz] = [x - 4, y - Math.sin(up) * far, z - 4 - Math.cos(up) * far];
    const deep = -(dy * Math.sin(up) + dz * Math.cos(up));
    const high = dy * Math.cos(up) - dz * Math.sin(up);
    const k = 1 / (2 * Math.tan(Math.PI / 8) * deep);
    const [w, h] = [(size * k * box.height) / box.width, size * k];
    return look(0.5 + (dx * k * box.height) / box.width - w / 2, 0.5 - high * k - h / 2, w, h);
  };
  /** Nothing is drawn while nothing changes: it would only empty a phone's battery. */
  const rests = async () => {
    await page.evaluate(() => {
      if (window.draws !== undefined) return;
      window.draws = 0;
      for (const k of ["drawElements", "drawElementsInstanced"]) {
        const draw = WebGL2RenderingContext.prototype[k];
        WebGL2RenderingContext.prototype[k] = function (...a) {
          window.draws++;
          return draw.apply(this, a);
        };
      }
    });
    const draws = () => page.evaluate(() => window.draws);
    await sleep(1500);
    const before = await draws();
    await sleep(2500);
    const after = await draws();
    check("it rests when nothing changes", after === before, after - before);
    const box = await page.locator("#loma-3d").boundingBox();
    await page.mouse.move(box.x + 400, box.y + 200);
    await page.mouse.down();
    await page.mouse.move(box.x + 430, box.y + 200, { steps: 3 });
    await page.mouse.up();
    await until("it to draw when turned", async () => (await draws()) > after, 5000);
  };
  return { page, errors, opened, close, isReady, ready, look, at, around, rests };
}

/** Something flat or standing on a rectangle (mm), for a design file. */
function onRect(file, n, type, area_type, x, y, w, h, fill) {
  const line = (x, y) => ({ type: "line", to: { x, y } });
  const shape = { start: { x, y }, segments: [line(x + w, y), line(x + w, y + h), line(x, y + h), line(x, y)], closed: true, hint: null };
  const style = { fill: fill || null, stroke: null, material: null };
  const kind = type === "structure" ? { type, kind: "shed", footprint: shape, height: 2200 } : type === "area" ? { type, area_type, shape } : { type, shape };
  return { ...file.objects[0], id: `aaaaaaaa-3c67-4bed-978b-966ddd620ae${n}`, name: type, storey: undefined, style, kind };
}

const checks = {
  /** The Import button reads the file, and says so when it can't. */
  async import(context) {
    const page = await visit(context);
    await drop(page, design("Backup"));
    await panel(page);
    const [download] = await Promise.all([
      page.waitForEvent("download"),
      page.getByRole("button", { name: /Download \.loma/ }).click(),
    ]);
    const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "loma-")), "backup.loma.json");
    await download.saveAs(file);
    const bad = file.replace("backup", "bad");
    fs.writeFileSync(bad, "not a design");
    const pick = async (f) => {
      await panel(page);
      const [chooser] = await Promise.all([
        page.waitForEvent("filechooser"),
        page.getByRole("button", { name: /^Import/ }).click(),
      ]);
      await chooser.setFiles(f);
    };
    await pick(file);
    await until("the imported design", async () => (await title(page)) === "Backup (imported)");
    const list = await stored(page);
    check("both designs are kept, with the same objects", list.length === 2 && list[0].objects === list[1].objects, list);
    await pick(bad);
    await until("a message about the bad file", async () => (await page.locator(".file-message").count()) > 0);
    check("a bad file changes nothing", (await stored(page)).length === 2, await stored(page));
  },

  /** Two tabs editing one design: both edits survive. */
  async tabs(context) {
    const a = await visit(context);
    await drop(a, design());
    const before = (await stored(a))[0].objects;
    const b = await visit(context);
    await drawBed(a);
    await settled(a);
    await rename(b, "Tab B");
    await settled(b);
    let list = await stored(b);
    const kept = list.find((d) => d.id === ID);
    check("tab A's bed is still there", kept && kept.objects === before + 1 && kept.name === "Test", list);
    check("tab B's rename is kept as a copy", list.length === 2 && list.some((d) => d.name === "Tab B (copy)"), list);
    check("tab B now shows the copy", (await title(b)) === "Tab B (copy)", await title(b));
    check("and says why", /another tab/.test(await b.locator(".file-message").innerText()), "");
    // both go on saving to their own design
    await rename(b, "Mine");
    await settled(b);
    await rename(a, "Theirs");
    await settled(a);
    list = await stored(a);
    check("each tab keeps its own", list.length === 2 && list.map((d) => d.name).sort().join() === "Mine,Theirs", list);
  },

  /** A design deleted in one tab and edited in another isn't lost or brought back. */
  async deleted(context) {
    const a = await visit(context);
    await drop(a, design());
    const b = await visit(context);
    await panel(a);
    await a.locator(".design-row.current .design-delete").click();
    await a.locator(".confirm .danger").click();
    await until("the design to go", async () => !(await stored(a)).some((d) => d.id === ID));
    await rename(b, "Edited");
    await settled(b);
    const list = await stored(b);
    check("the deleted design stays deleted", !list.some((d) => d.id === ID), list);
    check("the edit is kept as a copy", list.some((d) => d.name === "Edited (copy)"), list);
  },

  /** Importing where this tab's list is out of date replaces nothing. */
  async stale(context) {
    const a = await visit(context);
    const b = await visit(context);
    await drop(b, design());
    await drawBed(b);
    await settled(b);
    const [newer] = await stored(b);
    await a.evaluate(() => (window.__before = true));
    await drop(a, design());
    await until("the import", async () => (await title(a)) === "Test (imported)");
    const list = await stored(a);
    check("the newer design is untouched", list.find((d) => d.id === ID)?.objects === newer.objects, list);
    check("the import is separate", list.length === 2, list);
  },

  /** Switching designs while a save is under way isn't taken for another tab. */
  async quick(context) {
    const page = await visit(context);
    await drop(page, design());
    for (let i = 0; i < 6; i++) {
      await rename(page, `Name ${i}`);
      await sleep(700 + i * 90); // around the moment a save starts
      await rename(page, `Again ${i}`);
      await page.getByRole("button", { name: /^New design/ }).click();
      await page.keyboard.press("Escape");
      await sleep(100);
    }
    await settled(page);
    const list = await stored(page);
    check("one tab never makes a copy", list.length === 1 && list[0].name === "Again 5", list);
  },

  /** "Saved" goes the moment something changes, and comes back once it's stored. */
  async label(context) {
    const page = await visit(context);
    await drop(page, design());
    await saved(page);
    await panel(page);
    await page.locator("#design-name").fill("Fast edit");
    const shown = await page.evaluate(async () => {
      document.querySelector("#design-name").dispatchEvent(new Event("change", { bubbles: true }));
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      return document.querySelector(".save-status").dataset.status;
    });
    check("not Saved while it isn't", shown === "saving", shown);
    await saved(page);
    check("stored once it says Saved", (await stored(page))[0].name === "Fast edit", await stored(page));
  },

  /** Leaving with an unsaved change asks first; hiding the tab saves at once. */
  async leaving(context) {
    const page = await visit(context);
    await drop(page, design());
    await saved(page);
    let asked = 0;
    page.on("dialog", (d) => (asked++, d.type() === "beforeunload" ? d.dismiss() : d.accept()));
    await rename(page, "Quick");
    page.reload({ timeout: 1500 }).catch(() => {});
    await until("the browser to ask", async () => asked === 1);
    await until("the edit to be stored", async () => (await stored(page))[0].name === "Quick");
    await saved(page);
    await rename(page, "Hidden");
    await page.evaluate(() => {
      Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
      document.dispatchEvent(new Event("visibilitychange", { bubbles: true }));
    });
    await until("a save at once", async () => (await stored(page))[0].name === "Hidden", 400);
    await saved(page);
    await page.reload();
    check("nothing to ask about once saved", asked === 1, asked);
    // a name typed, but the box not left yet
    await page.waitForSelector("svg.plan");
    await until("the design", async () => (await title(page)) === "Hidden");
    await panel(page);
    await page.locator("#design-name").pressSequentially(" too");
    page.reload({ timeout: 1500 }).catch(() => {});
    await until("the browser to ask again", async () => asked === 2);
    await until("the typed name to be stored", async () => /too/.test((await stored(page))[0].name));
  },

  /** An edit made while another design is on its way isn't dropped. */
  async between(context) {
    const page = await visit(context, () => {
      // reading designs takes 600 ms longer once __slow is set
      for (const name of ["get", "getAll"]) {
        const read = IDBObjectStore.prototype[name];
        IDBObjectStore.prototype[name] = function (...args) {
          const request = read.apply(this, args);
          if (!window.__slow || this.name !== "designs" || this.transaction.mode !== "readonly") return request;
          const listen = request.addEventListener.bind(request);
          const late = (f) => (e) => setTimeout(() => (f.handleEvent ? f.handleEvent(e) : f.call(request, e)), 600);
          request.addEventListener = (type, f, o) => listen(type, type === "success" ? late(f) : f, o);
          Object.defineProperty(request, "onsuccess", { set: (f) => f && listen("success", late(f)) });
          return request;
        };
      }
    });
    await sleep(500);
    await drop(page, design("First"));
    await panel(page);
    await page.getByRole("button", { name: /^New design/ }).click();
    await page.locator(".template-tile").first().click();
    await until("the new design", async () => (await title(page)) !== "First");
    await rename(page, "Second");
    await settled(page);
    await page.evaluate(() => (window.__slow = true));
    await panel(page);
    await page.locator(".design-open", { hasText: "First" }).click();
    await rename(page, "Edited while opening");
    await until("First to open", async () => (await title(page)) === "First");
    let names = (await stored(page)).map((d) => d.name);
    check("opening keeps the edit", names.includes("Edited while opening"), names);
    await panel(page);
    await page.getByRole("button", { name: /^New design/ }).click();
    await page.locator(".template-tile").nth(1).click();
    await page.evaluate(() => {
      const box = document.querySelector("#design-name") || (document.querySelector(".design-btn").click(), null);
      return box && ((box.value = "Edited before new"), box.dispatchEvent(new Event("change", { bubbles: true })));
    });
    await page.evaluate(async () => {
      await new Promise((r) => requestAnimationFrame(r));
      const box = document.querySelector("#design-name");
      box.value = "Edited before new";
      box.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await until("the new design", async () => !/First|Edited/.test(await title(page)));
    names = (await stored(page)).map((d) => d.name);
    check("a new design keeps the edit", names.includes("Edited before new"), names);
  },

  /** The reason for a copy is shown even when it's made on the way to a new design. */
  async told(context) {
    const a = await visit(context);
    await drop(a, design());
    const b = await visit(context);
    await rename(a, "From A");
    await settled(a);
    await rename(b, "From B");
    await b.getByRole("button", { name: /^New design/ }).click();
    await b.locator(".template-tile").first().click();
    await until("the message", async () => /another tab/.test((await b.locator(".file-message").allInnerTexts()).join()));
    const names = (await stored(b)).map((d) => d.name);
    check("both are kept", names.includes("From A") && names.includes("From B (copy)"), names);
  },

  /** A tab still on an older version lets go, so it can't write over this one. */
  async older(context) {
    const old = await context.newPage();
    await old.goto(base + "blank");
    await old.evaluate(
      ([id, json]) =>
        new Promise((res) => {
          const open = indexedDB.open("loma", 3);
          open.onupgradeneeded = () => {
            open.result.createObjectStore("designs", { keyPath: "id" }).put({ id, name: "Old", modified: 5, json });
            open.result.createObjectStore("images");
            open.result.createObjectStore("plants", { keyPath: "id" });
          };
          open.onsuccess = () => {
            open.result.onversionchange = () => (open.result.close(), (window.__letGo = true));
            res();
          };
        }),
      [ID, design("Old")],
    );
    const page = await visit(context);
    check("the older tab was told", await old.evaluate(() => window.__letGo), "nothing");
    check("the stored design opens", (await title(page)) === "Old", await title(page));
    await rename(page, "Now new");
    await settled(page);
    const list = await stored(page);
    check("and is saved in place", list.length === 1 && list[0].name === "Now new", list);
  },

  /** An edit made before the list of designs has loaded is saved too. */
  async early(context) {
    const first = await visit(context);
    await drop(first, design());
    await first.close();
    // a slow start: the list of designs takes 4 s to arrive
    const page = await visit(context, () => {
      const getAll = IDBObjectStore.prototype.getAll;
      IDBObjectStore.prototype.getAll = function (...args) {
        const request = getAll.apply(this, args);
        if (this.name !== "designs" || window.__asked) return request;
        window.__asked = performance.now();
        const listen = request.addEventListener.bind(request);
        const late = (f) => (e) => setTimeout(() => (f.handleEvent ? f.handleEvent(e) : f.call(request, e)), 4000);
        request.addEventListener = (type, f, o) => listen(type, type === "success" ? late(f) : f, o);
        Object.defineProperty(request, "onsuccess", { set: (f) => f && listen("success", late(f)) });
        return request;
      };
    });
    await page.waitForFunction(() => window.__asked && performance.now() - window.__asked > 3500);
    await drawBed(page);
    await sleep(3000);
    await saved(page);
    const list = await stored(page);
    check("the early edit is stored", list.length === 2 && list.some((d) => d.id !== ID && d.objects === 1), list);
  },

  /** A file with an absurd size is refused, and says why. */
  async absurd(context) {
    const page = await visit(context);
    await page.evaluate((text) => {
      const data = new DataTransfer();
      data.items.add(new File([text], "x.loma.json", { type: "application/json" }));
      document.querySelector("svg.plan").dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: data }));
    }, withBed(1e12, "Absurd"));
    await sleep(500);
    await panel(page);
    await until("the message", async () => /far too large/.test((await page.locator(".file-message").allInnerTexts()).join()));
    check("nothing is stored", !(await stored(page)).some((d) => d.name === "Absurd"), await stored(page));
  },

  /** An absurd design stored earlier doesn't keep the others from opening. */
  async lockout(context) {
    const first = await visit(context);
    await drop(first, design("Good"));
    const id = "bbbbbbbb-3c67-4bed-978b-966ddd620ae6";
    await put(first, { id, name: "Absurd", modified: Date.now() + 60000, json: withBed(1e12, "Absurd", id) });
    await first.close();
    const page = await visit(context);
    await until("the good design", async () => (await title(page)) === "Good");
    await panel(page);
    const row = page.locator(".design-row", { hasText: "Absurd" });
    check("the absurd one is listed as such", /Can't open/.test(await row.innerText()), await row.innerText());
    await rename(page, "Still works");
    await settled(page);
    await row.locator(".design-delete").click();
    await row.locator(".danger").click();
    await until("it to be deleted", async () => (await stored(page)).length === 1);
    check("the good one is kept", (await stored(page))[0].name === "Still works", await stored(page));
  },

  /** A curve 1,000 km across and a longer sofa are silly but allowed: Loma stays quick. */
  async vast(context) {
    const page = await visit(context);
    const file = JSON.parse(withBed(1e9, "Vast"));
    const sofa = { type: "furniture", catalog_id: "sofa-3", center: { x: 0, y: 0 }, width: 1e10, depth: 900, height: 800, rotation: 0 };
    file.objects.push({ ...file.objects.at(-1), id: "cccccccc-3c67-4bed-978b-966ddd620ae6", name: "Sofa", kind: sofa });
    await drop(page, JSON.stringify(file));
    await page.reload();
    await until("the design", async () => (await title(page)) === "Vast");
    const start = Date.now();
    await rename(page, "Vast 2");
    await page.getByRole("button", { name: /list/i }).first().click();
    await saved(page);
    check("it answers within 3 s", Date.now() - start < 3000, Date.now() - start);
  },

  /** Two files whose pictures share a name: each design keeps its own. */
  async pictures(context) {
    const page = await visit(context);
    // 1 × 1 PNGs: red and blue
    const png = {
      red: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC",
      blue: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYPgPAAEDAQAIicLsAAAAAElFTkSuQmCC",
    };
    const traced = (name, data) => {
      const background = { image_ref: "test-photo", mime: "image/png", width_px: 1, height_px: 1, origin: { x: 0, y: 0 }, mm_per_px: 1000, rotation: 0, opacity: 1, locked: false };
      return JSON.stringify({ ...JSON.parse(design(name)), background, images: [{ ref: "test-photo", mime: "image/png", data }] });
    };
    /** The stored picture of each design, by the design's name. */
    const pictures = () =>
      page.evaluate(
        () =>
          new Promise((res, rej) => {
            const open = indexedDB.open("loma");
            open.onerror = () => rej(open.error);
            open.onsuccess = () => {
              const tx = open.result.transaction(["designs", "images"]);
              const all = tx.objectStore("designs").getAll();
              const out = {};
              all.onsuccess = () => {
                for (const r of all.result) {
                  const ref = JSON.parse(r.json).background?.image_ref;
                  if (ref) tx.objectStore("images").get(ref).onsuccess = (e) => (out[r.name] = e.target.result);
                }
              };
              tx.oncomplete = async () => {
                open.result.close();
                for (const [name, blob] of Object.entries(out)) {
                  const bytes = blob ? new Uint8Array(await blob.arrayBuffer()) : [];
                  out[name] = btoa(String.fromCharCode(...bytes));
                }
                res(out);
              };
            };
          }),
      );
    await drop(page, traced("Red", png.red));
    check("the first picture is stored", (await pictures()).Red === png.red, await pictures());
    await drop(page, traced("Blue", png.blue));
    await until("the second design", async () => (await stored(page)).length === 2);
    const now = await pictures();
    check("each keeps its own picture", now.Red === png.red && now["Blue (imported)"] === png.blue, now);
    await until("the picture on the plan", async () => (await page.locator("svg.plan image").count()) === 1);
  },

  /** An open switch's history and an open sensor's chart follow the live news. */
  async devices(context) {
    const hub = await standInHub();
    try {
      await context.addInitScript((address) => localStorage.setItem("loma.hub", JSON.stringify({ address, key: "k" })), hub.address);
      const page = await visit(context);
      const file = JSON.parse(design("Sensors"));
      const at = { v1: 2000, s1: 6000 };
      file.objects = Object.entries(at).map(([device, x], i) => ({
        ...file.objects[0],
        id: `${i}ddddddd-3c67-4bed-978b-966ddd620ae6`,
        name: device,
        storey: undefined,
        kind: { type: "sensor", device, position: { x, y: 2000 } },
      }));
      await drop(page, JSON.stringify(file));
      await until("the live stream", () => hub.listening());
      const open = async (device) => {
        const [x, y] = await page.evaluate((x) => {
          const m = document.querySelector("svg.plan .plan-content").getScreenCTM();
          return [m.a * x + m.e, m.d * 2000 + m.f];
        }, at[device]);
        await page.mouse.click(x, y);
      };
      /** After news it asks again; without news it doesn't. */
      const follows = async (device, path, news) => {
        await until(`${device}'s first history`, () => hub.count(path) > 0);
        await sleep(300);
        for (let i = 0; i < 2; i++) {
          const before = hub.count(path);
          news();
          await until(`${device}'s history again after news`, () => hub.count(path) > before, 5000);
          await sleep(300);
        }
        const before = hub.count(path);
        await sleep(3500);
        check(`${device}: no news, no more requests`, hub.count(path) === before, [before, hub.count(path)]);
      };
      const reading = () => hub.send("reading", { device: "s1", kind: "moisture", value: 40, at: Date.now() });
      await open("v1");
      await follows("v1", "/v1/switch-history", () => hub.send("switch", { device: "v1", state: "on", run_ends: Date.now() + 60000 }));
      // readings that come faster than the Hub's answers: still drawn, and not asked for each time
      const often = setInterval(reading, 100);
      hub.slow = 400;
      await open("s1");
      await until("the chart, with news pouring in", async () => (await page.locator(".sensor-chart path").count()) > 0, 4000);
      await sleep(2000);
      check("few requests", hub.count("/s1/history") <= 3, hub.count("/s1/history"));
      clearInterval(often);
      hub.slow = 0;
      await sleep(4000); // the last of that news is asked for
      await follows("s1", "/s1/history", reading);
    } finally {
      hub.close();
    }
  },

  /** The empty plan names what is really on the screen: phones have no Plot button. */
  async phone(context) {
    const page = await visit(context);
    const hint = () => page.locator(".empty-card").innerText();
    check("a computer's hint names Plot", /pick the Plot tool/.test(await hint()), await hint());
    await page.setViewportSize({ width: 390, height: 844 });
    await sleep(300);
    const seen = await hint();
    check("a phone's hint starts at Ground", /Ground/.test(seen) && !/pick the Plot tool/.test(seen), seen);
    await page.locator(".phone-bar").getByRole("button", { name: "Ground" }).click();
    await page.locator(".phone-sheet").getByRole("button", { name: "Plot" }).click();
  },

  /** Garden, House and Care are one switch, and a design opens where it was left. */
  async sections(context) {
    const page = await smallGarden(context);
    const names = () => page.locator(".top-bar .segmented button").allInnerTexts();
    const on = (page) => page.locator(".top-bar .segmented [aria-pressed=true]").allInnerTexts();
    const go = async (name) => (await page.locator(".top-bar").getByRole("button", { name, exact: true }).click(), await sleep(200));
    const is = async (name, why) => {
      const seen = await on(page);
      check(why, seen.join() === name, seen);
    };
    const objects = async () => (await settled(page), (await stored(page))[0].objects);
    check("one switch of three", (await names()).join() === "Garden,House,Care", await names());
    await is("Garden", "a new design starts in Garden");

    // from House to Care: nothing of the house stays picked or half drawn
    await go("House");
    await page.keyboard.press("w");
    await page.mouse.click(500, 700);
    await page.mouse.click(800, 700);
    await page.keyboard.press("Enter");
    await page.keyboard.press("v");
    const walls = await objects();
    await page.mouse.click(650, 700);
    await page.waitForSelector(".inspector");
    await page.keyboard.press("w");
    await page.mouse.click(500, 600);
    await page.mouse.move(700, 600);
    await go("Care");
    await is("Care", "House to Care in one press");
    check("nothing is picked", (await page.locator(".inspector, .plant-card").count()) === 0);
    check("there are no tools", (await page.locator(".tool-panel").count()) === 0);
    await page.mouse.click(700, 600);
    check("nothing is drawn", (await objects()) === walls, walls);
    await go("House");
    await is("House", "and back");

    // reopened where it was left
    const reload = async () => {
      await page.reload();
      await until("the design", async () => (await title(page)) === "Small back garden");
      await sleep(300);
    };
    for (const name of ["House", "Care", "Garden"]) {
      await go(name);
      await reload();
      await is(name, `${name} after a reload`);
    }
    // this design was in House, another one in Care
    await go("House");
    await page.evaluate(() => localStorage.setItem("loma-mode", "garden"));
    await reload();
    await is("House", "the design's own part wins");
    // a reminder's link
    await page.evaluate(() => localStorage.setItem("loma-mode", "design"));
    await page.goto(base + "?week=1");
    await until("the design", async () => (await title(page)) === "Small back garden");
    await sleep(300);
    await is("Care", "a reminder opens Care");
    check("with This week", (await page.locator(".week-card").count()) > 0);

    // a job that is due is shown from House too
    const file = JSON.parse(design("Due"));
    const plant = { type: "plant", position: { x: 9000, y: 9000 }, spread: 900, height: 900, symbol: "round", category: "shrub", catalog_id: null };
    const id = "aaaaaaaa-3c67-4bed-978b-966ddd620ae6";
    file.objects.push({ ...file.objects[0], id, name: "Rose", storey: undefined, kind: plant });
    file.tasks = [{ id: "9716c3d4-3c67-4bed-978b-966ddd620ae6", job: "fed", product: null, target: { type: "plants", ids: [id] }, repeat: { type: "every", days: 30 }, months: null, first_due: "2026-01-01" }];
    const due = await visit(await context.browser().newContext({ serviceWorkers: "block" }));
    await drop(due, JSON.stringify(file));
    await due.locator(".top-bar").getByRole("button", { name: "House", exact: true }).click();
    await due.locator(".due-show").click();
    await sleep(200);
    check("Show goes from House to Care", (await on(due)).join() === "Care", await on(due));
    check("and opens This week", (await due.locator(".week-card").count()) === 1);

    // Care has no Plot tool to name
    const empty = await visit(await context.browser().newContext({ serviceWorkers: "block" }));
    await empty.locator(".top-bar").getByRole("button", { name: "Care", exact: true }).click();
    const card = await empty.locator(".empty-card").innerText();
    check("an empty plan in Care offers a template only", /template/.test(card) && !/Plot/.test(card), card);
  },

  /** The header keeps its height, its switch stays put, and nothing in it touches or sticks out. */
  async header(context) {
    const long = "Attic with the long name";
    const file = JSON.parse(design("My garden"));
    file.storeys[0].name = long;
    const measure = (page) =>
      page.evaluate(() => {
        const at = (el) => el.getBoundingClientRect();
        const bar = document.querySelector(".top-bar");
        const box = at(bar);
        const shown = [...bar.querySelectorAll("button")].filter((b) => at(b).width);
        const name = (b) => b.getAttribute("aria-label") || b.innerText;
        const out = shown.filter((b) => at(b).left < box.left || at(b).right > box.right || at(b).bottom > box.bottom).map(name);
        const touching = shown.flatMap((a, i) =>
          shown.slice(i + 1).filter((b) => at(a).left < at(b).right - 0.5 && at(b).left < at(a).right - 0.5 && at(a).top < at(b).bottom - 0.5 && at(b).top < at(a).bottom - 0.5).map((b) => `${name(a)} / ${name(b)}`),
        );
        const pressed = [...bar.querySelectorAll(".segmented button")].map((b) => at(b).left);
        return { height: box.height, out, touching, pressed, scrolls: bar.scrollWidth > bar.clientWidth, names: shown.map(name) };
      });
    const go = async (page, name) => (await page.locator(".top-bar").getByRole("button", { name, exact: true }).click(), await sleep(80));
    const everyWidth = async (page, widths, height, more = "") => {
      for (const width of widths) {
        await sized(page, width, 800);
        let first;
        for (const part of ["Garden", "House", "Care"]) {
          await go(page, part);
          const seen = await measure(page);
          const where = `${width} px, ${part}${more}`;
          check(`${where}: its height`, seen.height === height, seen.height);
          check(`${where}: all inside`, !seen.out.length && !seen.scrolls, seen.out);
          check(`${where}: nothing touches`, !seen.touching.length, seen.touching);
          first ??= seen.pressed;
          check(`${where}: the switch stands still`, seen.pressed.every((x, i) => Math.abs(x - first[i]) < 1), [first, seen.pressed]);
        }
      }
    };
    const phones = [320, 344, 360, 375, 390, 430];
    const wide = [769, 820, 900, 1024, 1130, 1230, 1241, 1280, 1366, 1440, 1500, 1640, 1920];
    const phone = await visit(await onPhone(context));
    const page = await visit(context);
    for (const p of [phone, page]) await drop(p, JSON.stringify(file));
    await Promise.all([everyWidth(phone, phones, 93), everyWidth(page, wide, 48)]);

    // Saving… and Saved take the same room
    await sized(page, 1024, 800);
    const [saved, saving] = await page.evaluate(() => {
      const word = document.querySelector(".save-word");
      const left = () => document.querySelector(".segmented").getBoundingClientRect().left;
      const was = word.firstChild.data;
      const seen = ["Saved", "Saving…"].map((w) => ((word.firstChild.data = w), left()));
      word.firstChild.data = was;
      return seen;
    });
    check("saving doesn't move the switch", Math.abs(saved - saving) < 1, [saved, saving]);

    // the smallest phones have 3D in the menu, in House
    for (const [width, inBar] of [[360, false], [390, true]]) {
      await sized(phone, width, 800);
      await go(phone, "House");
      check(`${width} px: 3D in the bar`, (await measure(phone)).names.includes("3D view") === inBar, inBar);
      await phone.getByRole("button", { name: "More" }).click();
      const lines = await phone.locator(".more-menu [role^=menuitem]:visible").allInnerTexts();
      check(`${width} px: or in the menu`, lines.filter((l) => /3D/.test(l)).length === (inBar ? 0 : 1), lines);
      await phone.keyboard.press("Escape");
    }

    // long names
    for (const p of [phone, page]) {
      await go(p, "House");
      await p.locator(".floor-btn").click();
      await p.locator(".floor-menu").getByRole("button", { name: long }).click();
      await rename(p, "A very long name for a design ".repeat(3).slice(0, 80));
      await p.locator(".design-btn").click();
    }
    await Promise.all([everyWidth(phone, [320, 375, 390], 93, ", long names"), everyWidth(page, [769, 820, 1024, 1230, 1241, 1280], 48, ", long names")]);

    // focus shows on every button
    await sized(page, 1360, 830);
    await go(page, "House");
    await page.locator(".design-btn").focus();
    const buttons = await page.locator(".top-bar button:enabled").count();
    await page.keyboard.press("Tab");
    await page.keyboard.press("Shift+Tab");
    for (let i = 0; i < buttons; i++) {
      const ring = await page.evaluate(() => {
        const el = document.activeElement;
        const s = getComputedStyle(el);
        return [!!el.closest(".top-bar"), s.outlineStyle, s.outlineWidth, s.outlineColor].join();
      });
      check("a focus ring that shows on green", ring === "true,solid,2px,rgb(150, 225, 185)", ring);
      await page.keyboard.press("Tab");
    }

    // what goes wrong with saving can be read
    const broken = await visit(await context.browser().newContext({ serviceWorkers: "block" }), () => {
      indexedDB.open = () => {
        throw new Error("no storage");
      };
    });
    await until("Not saved", async () => /Not saved/.test(await broken.locator(".save-status").innerText()));
    const colour = await broken.locator(".save-status").evaluate((el) => getComputedStyle(el).color);
    check("Not saved, in a red for green", colour === "rgb(255, 180, 169)", colour);
    // and doesn't push the design's name out
    for (const width of [900, 1024, 1240, 1280]) {
      await sized(broken, width, 800);
      const seen = await broken.locator(".design-btn").evaluate((b) => {
        const [name, word] = [b.querySelector(".design-title-text"), b.querySelector(".save-word")];
        const out = b.lastElementChild.getBoundingClientRect().right - b.getBoundingClientRect().right;
        // even a hundredth of a pixel too little puts "…" in the name
        const text = document.createRange();
        text.selectNodeContents(name);
        const cut = text.getBoundingClientRect().width - name.getBoundingClientRect().width;
        return { name: name.innerText, cut, word: word.clientWidth, out };
      });
      check(`${width} px: the name is beside Not saved`, seen.cut <= 0 && seen.word >= 60 && seen.out <= 0, seen);
    }
  },

  /** What can be typed in or chosen has an edge; what can only be read has none. */
  async boxes(context) {
    const page = await smallGarden(context);
    const edge = "rgb(125, 135, 124)";
    const look = (el) => el.evaluate((e) => ((e = getComputedStyle(e)), { shadow: e.boxShadow, fill: e.backgroundColor }));
    const outlined = async (what, el, colour = edge) => {
      const { shadow } = await look(el.first());
      check(`${what} has an edge`, shadow.startsWith(colour) && /inset/.test(shadow), shadow);
    };
    const box = (name) => page.locator(".inspector .field", { hasText: name });
    await pick(page, 6800, 2700);
    await outlined("Spread", box("Spread"));
    await outlined("Height", box("Height"));
    const read = await look(page.locator(".inspector .stat").first());
    check("In this plan has none", read.shadow === "none" && read.fill === "rgba(0, 0, 0, 0)", read);

    // what can't be used looks wrong
    const spread = box("Spread").locator("input");
    await spread.fill("abc");
    await spread.press("Enter");
    check("and says why", (await box("Spread").locator(".error").innerText()).length > 0);
    await outlined("a wrong size", box("Spread"), "rgb(179, 38, 30)");
    await spread.press("Escape");
    await spread.evaluate((e) => e.blur());
    await outlined("Spread again", box("Spread"));

    // a locked tree still takes a size, and looks like it
    await page.locator(".inspector .lock input").check();
    await sleep(200);
    await box("Spread").locator("input").fill("5");
    await box("Spread").locator("input").press("Enter");
    await until("the new size", async () => /^5(\.0+)? m$/.test(await box("Spread").locator("input").inputValue()));
    await page.locator(".inspector .lock input").focus();
    await outlined("a locked tree's Spread", box("Spread"));

    // a bed's sides
    await page.keyboard.press("Escape");
    await pick(page, 1250, 3900);
    await outlined("a side's length", page.locator(".edge-cell input"));
    await page.keyboard.press("Escape");
    await pick(page, 3800, 2700);
    const still = await look(page.locator(".edge-static").first());
    check("a side that can't be set has none", still.shadow === "none", still);

    await panel(page);
    await outlined("the design's name", page.locator(".design-title"));
    await page.locator(".design-btn").click();

    // the house: a ceiling, and a room's floor
    await page.locator(".top-bar").getByRole("button", { name: "House", exact: true }).click();
    await page.locator(".floor-btn").click();
    await page.getByRole("button", { name: /^Add a floor/ }).click();
    await page.locator(".floor-btn").click();
    await page.waitForFunction(() => document.activeElement.closest(".floor-menu")); // for Escape
    for (const id of ["floor-name", "floor-ceiling"]) await outlined(id, page.locator(".floor-fields .field", { has: page.locator(`#${id}`) }));
    await page.keyboard.press("Escape");
    await page.keyboard.press("r");
    for (const [x, y] of [[720, 640], [900, 640], [900, 730], [720, 730]]) await page.mouse.click(x, y);
    await page.keyboard.press("Enter");
    await page.waitForSelector("#field-floor");
    await outlined("a room's floor", page.locator(".inspector .field", { has: page.locator("#field-floor") }));
  },

  /** Turning a phone or resizing the window never loses the plan; a panel or keyboard never moves it. */
  async turning(context) {
    const phone = await smallGarden(await onPhone(context));
    const first = await plot(phone);
    for (let i = 0; i < 3; i++) {
      const turned = await sized(phone, 844, 390);
      check("the whole garden shows on a turned phone", within(turned.at, turned.plan), turned);
      const back = await sized(phone, 390, 844);
      check("turning back gives the first view", still(first, back), [first.at, back.at]);
    }
    await pick(phone, 6800, 2700);
    await sleep(SETTLED);
    const slid = await plot(phone); // out from under its sheet
    await phone.locator(".inspector input[type=text]").first().focus();
    check("a keyboard doesn't move the plan", still(slid, await sized(phone, 390, 500)), slid.at);
    await phone.evaluate(() => document.activeElement.blur());
    check("nor while it slides away", still(slid, await sized(phone, 390, 700)), slid.at);
    check("nor when it is gone", still(slid, await sized(phone, 390, 844)), slid.at);
    const turned = await sized(phone, 844, 390);
    check("and turning still fits after it", within(turned.at, turned.plan), turned);
    await phone.context().close();

    const page = await smallGarden(context);
    const small = await sized(page, 390, 844);
    check("the whole garden shows in a narrow window", within(small.at, small.plan), small);
    const wide = await sized(page, 1360, 830);
    check("and in a wide one", within(wide.at, wide.plan), wide);
    await page.getByRole("button", { name: "Layers" }).click();
    await sleep(200);
    check("a panel doesn't move the plan", still(wide, await plot(page)), wide.at);
    await page.getByRole("button", { name: "Layers" }).first().click();
    await page.locator(".tool-panel").getByRole("button", { name: /Hide tools|Shrink/ }).first().click();
    await sleep(200);
    check("nor do the tools", still(wide, await plot(page)), wide.at);
    await page.mouse.move(700, 400);
    await page.mouse.wheel(0, -600);
    await sleep(200);
    const close = await plot(page);
    check("zoomed in", close.zoom > wide.zoom * 2, close.zoom);
    const after = await sized(page, 1300, 700);
    const moved = Math.hypot(after.middle.x - close.middle.x, after.middle.y - close.middle.y) * close.zoom;
    check("the same spot stays in the middle", moved < 1 && Math.abs(after.zoom / close.zoom - 1) < 1e-6, [close, after]);
  },

  /** Fit shows the whole plan beside a panel, or above a sheet. */
  async fitting(context) {
    const page = await smallGarden(context);
    await page.setViewportSize({ width: 1500, height: 950 });
    await sleep(300);
    await pick(page, 6800, 2700);
    await page.locator(".status-btn.zoom").click();
    await sleep(200);
    const panel = await page.locator(".inspector").boundingBox();
    const beside = await plot(page);
    check("all of it is left of the panel", within(beside.at, { ...beside.plan, right: panel.x }), [beside, panel]);

    for (const size of PHONES) {
      const phone = await smallGarden(await onPhone(context, size));
      await pick(phone, 6800, 2700);
      await phone.getByRole("button", { name: "More" }).click();
      await phone.getByRole("menuitem", { name: "Fit" }).click();
      await sleep(200);
      const sheet = await phone.locator(".inspector").boundingBox();
      const above = await plot(phone);
      check("all of it is above the sheet", within(above.at, { ...above.plan, bottom: sheet.y }), [above, sheet]);
      await phone.context().close();
    }
  },

  /** 3D has a sky, grass that isn't one flat green, the person's own colours, and a night. */
  async natural(context) {
    const { page, errors, opened, close, isReady, ready, look, at, rests } = await in3d(context);
    const file = JSON.parse(design("3D"));
    const area = (...a) => onRect(file, ...a);
    const garden = (fill) =>
      JSON.stringify({
        ...file,
        storeys: [],
        // where noon is noon on this computer's clock
        location: { lat: 50, lon: ((-new Date(new Date().getFullYear(), 2, 21).getTimezoneOffset() / 4 + 540) % 360) - 180 },
        objects: [
          area(1, "plot_boundary", null, 0, 0, 12000, 12000),
          area(2, "area", "lawn", 1000, 1000, 10000, 10000, fill),
          area(3, "area", "gravel", 1000, 0, 10000, 900),
          area(4, "structure", null, 100, 100, 1500, 1500),
          ...(fill ? ["paving", "water", "bed"].map((kind, i) => area(5 + i, "area", kind, 11100, 1000 + 2000 * i, 800, 1500)) : []),
        ],
      });
    const show = async (fill) => {
      await drop(page, garden(fill));
      await page.keyboard.press("3");
    };
    // plain it has some 60 colours, with grass some 280
    const lawn = () => look(0.42, 0.4, 0.16, 0.12);
    const bright = ({ mean }) => mean[0] + mean[1] + mean[2];

    // the patterns come even while the time is being dragged
    await page.evaluate(() => {
      let n = 0;
      window.dragging = setInterval(() => {
        const time = document.querySelector(".view3d input[type=range]");
        if (time) ((time.value = 700 + (n++ % 20) * 5), time.dispatchEvent(new Event("input", { bubbles: true })));
      }, 20);
    });
    await show(null);
    await opened();
    await until("patterns while the time is dragged", async () => (await lawn()).colours > 150, 30000);
    await page.evaluate(() => clearInterval(dragging));
    await ready();
    await page.locator(".view3d input[type=range]").nth(1).evaluate((el) => ((el.value = 80), el.dispatchEvent(new Event("input", { bubbles: true }))));
    await at(13 * 60);
    const day = await lawn();
    check("grass is green", day.mean[1] > day.mean[0] && day.mean[1] > day.mean[2] + 20, day);
    check("grass isn't one flat colour", day.colours > 150, day);
    const [shade, open] = [await look(0.345, 0.3, 0.015, 0.02), await look(0.5, 0.3, 0.1, 0.02)];
    check("the shed has a shadow", bright(shade) < 0.6 * bright(open), [shade, open]);
    // tilt down to the horizon
    const box = await page.locator("#loma-3d").boundingBox();
    await page.mouse.move(box.x + 240, box.y + 160);
    await page.mouse.down();
    await page.mouse.move(box.x + 240, box.y + 60, { steps: 5 });
    await page.mouse.move(box.x + 240, box.y - 40, { steps: 5 });
    await page.mouse.up();
    const [sky, land] = [await look(0.3, 0.02, 0.4, 0.06), await look(0.02, 0.8, 0.15, 0.15)];
    check("a blue sky", sky.mean[2] > sky.mean[0] + 15, sky);
    check("over the land", Math.abs(sky.mean[2] - land.mean[2]) > 40, [sky, land]);
    await at(2 * 60);
    const [night, field] = [await look(0, 0.15, 1, 0.4), await look(0.02, 0.8, 0.15, 0.15)];
    await at(13 * 60);
    const noon = await look(0, 0.15, 1, 0.4);
    check("night is dark", bright(night) < bright(noon) / 3, [night, noon]);
    check("but you can see the land", bright(field) > 60, field);
    await close();

    // another design, with new patterns; close it and come back before they are made
    await show([200, 30, 30, 255]);
    check("the patterns aren't made yet", !(await isReady()), true);
    await close();
    await page.keyboard.press("3");
    await ready();
    const red = await lawn();
    check("a lawn the person made red is red", red.mean[0] > 2 * red.mean[1] && red.mean[0] > 2 * red.mean[2], red);
    await rests();
    check("no errors", errors.length === 0, errors);
  },
  /** Plants in 3D have leaves, flowers in their own colour and dappled shade, whatever is opened when. */
  async plants(context) {
    const { page, errors, opened, close, ready, around } = await in3d(context);
    const file = JSON.parse(design("Plants"));
    const plant = (n, category, symbol, x, y, spread, height, catalog_id = null) => {
      const kind = { type: "plant", position: { x, y }, spread, height, symbol, category, catalog_id };
      return { ...onRect(file, n, "plot_boundary", null, 0, 0, 1, 1), name: category, kind };
    };
    const line = (n, kind) => {
      const shape = { start: { x: kind.from[0], y: kind.from[1] }, segments: [{ type: "line", to: { x: kind.to[0], y: kind.to[1] } }], closed: false, hint: null };
      const { from, to, ...rest } = kind;
      return { ...onRect(file, n, "plot_boundary", null, 0, 0, 1, 1), name: "line", kind: { ...rest, shape } };
    };
    const garden = (objects) =>
      JSON.stringify({ ...file, storeys: [], location: undefined, objects: [onRect(file, 1, "plot_boundary", null, 0, 0, 8000, 8000), onRect(file, 2, "area", "lawn", 500, 500, 7000, 7000), ...objects] });
    const first = garden([
      line(3, { type: "path", from: [5000, 500], to: [5000, 7000], width: 600 }),
      plant(4, "tree", "round", 2200, 2600, 3000, 4000),
      plant(5, "tree", "conifer", 6400, 1800, 2000, 3500),
      plant(6, "shrub", "spiky", 3800, 5600, 1400, 1000, "lavender"),
      line(7, { type: "linear", kind: "hedge", from: [600, 7200], to: [7400, 7200], thickness: 500, height: 700 }),
    ]);
    const second = garden([plant(4, "shrub", "round", 2200, 2600, 3000, 2500), plant(5, "tree", "round", 5600, 2600, 2400, 3500)]);
    const show = async (json) => {
      await drop(page, json);
      await page.keyboard.press("3");
      await opened();
    };
    const crown = () => around(2.2, 2.6, 2.6, 1);
    // a smooth ball's darkest and brightest parts differ by a seventh
    const uneven = ({ dark, light }) => light > 1.35 * dark;
    const leafy = (seen) => seen.mean[1] > seen.mean[0] && seen.mean[1] > seen.mean[2] && uneven(seen);

    await show(first);
    await ready();
    if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
    const hedge = await around(3, 0.4, 7.45, 0.4);
    check("a hedge isn't a flat box", hedge.light > 1.12 * hedge.dark, hedge);
    check("a tree has leaves", leafy(await crown()), await crown());
    check("so has a conifer", leafy(await around(6.4, 1.2, 1.8, 0.8)), await around(6.4, 1.2, 1.8, 0.8));
    const lavender = await around(3.8, 0.8, 5.6, 0.7);
    check("lavender is purple", lavender.purple > 0.08, lavender);
    const shade = await around(3.6, 0, 1.6, 1.2);
    check("light comes through a tree", shade.light > 1.5 * shade.dark, shade);

    // one design after the other, while plants are still growing
    await close();
    for (let i = 0; i < 5; i++) {
      await show(i % 2 ? first : second);
      await close();
    }
    await show(first);
    await ready();
    check("the first garden's tree is there", leafy(await crown()), await crown());
    await close();
    await show(second);
    await ready();
    check("and the second's shrub", leafy(await around(2.2, 1.5, 2.6, 1)), await around(2.2, 1.5, 2.6, 1));
    check("no errors", errors.length === 0, errors);
  },
  /** In 3D you look through a window, in by an open door, and see furniture in the person's colour. */
  async home(context) {
    const { page, errors, opened, ready, at, around, rests } = await in3d(context);
    const file = JSON.parse(design("Home"));
    const thing = (n, kind, fill) => ({ ...onRect(file, n, "plot_boundary", null, 0, 0, 1, 1, fill), name: kind.type, kind });
    const wall = thing(3, { type: "wall", start: { x: 500, y: 4000 }, end: { x: 7500, y: 4000 }, thickness: 200, height: 2500 });
    const opening = (n, at, kind) => thing(n, { type: "opening", on: { wall: wall.id, at }, width: 1400, kind });
    const objects = [
      onRect(file, 1, "plot_boundary", null, 0, 0, 8000, 8000),
      onRect(file, 2, "area", "lawn", 0, 0, 8000, 8000),
      wall,
      opening(4, 1800, { type: "window", sill: 900, head: 2100 }),
      opening(5, 4700, { type: "door", style: "single", height: 2100, flip_hinge: false, flip_side: true }),
      thing(6, { type: "furniture", catalog_id: "sofa-3", center: { x: 2200, y: 5100 }, width: 2100, depth: 900, height: 800, rotation: 0 }, [200, 30, 30, 255]),
    ];
    const lon = ((-new Date(new Date().getFullYear(), 2, 21).getTimezoneOffset() / 4 + 540) % 360) - 180;
    await drop(page, JSON.stringify({ ...file, storeys: [], location: { lat: 50, lon }, objects }));
    await page.keyboard.press("3");
    await opened();
    await ready();
    await page.locator(".view3d input[type=range]").nth(1).evaluate((el) => ((el.value = 80), el.dispatchEvent(new Event("input", { bubbles: true }))));
    await at(13 * 60);
    if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
    // how much greener than grey, as a share
    const green = ({ mean: [r, g, b] }) => (g - (r + b) / 2) / g;
    // the same strip of lawn behind the wall, through the window and through the door
    const [glass, air] = [await around(2.0, 1.6, 4, 0.25), await around(5.4, 1.6, 4, 0.25)];
    check("the lawn shows through the window", green(glass) > 0.08, [glass, air]);
    check("and there is glass in it", green(glass) < 0.85 * green(air), [glass, air]);
    const [step, lawn] = [await around(5.3, 0.02, 4, 0.08), await around(6.5, 0, 6, 0.3)];
    check("no grass in the doorway", green(step) < 0.3 * green(lawn), [step, lawn]);
    const sofa = await around(2.2, 0.5, 5.1, 0.5);
    check("the sofa is red", sofa.mean[0] > 2 * sofa.mean[1] && sofa.mean[0] > 2 * sofa.mean[2], sofa);
    check("and not one flat red", sofa.colours > 120, sofa); // a plain block has 15
    await rests();
    check("no errors", errors.length === 0, errors);
  },

  /** One click puts a roof on a house: in 3D it is there, comes off to look in, and is kept. */
  async roof(context) {
    const { page, errors, opened, close, ready, look, rests } = await in3d(context);
    const file = JSON.parse(design("Roof"));
    const thing = (n, kind) => ({ ...onRect(file, n, "plot_boundary", null, 0, 0, 1, 1), name: kind.type, kind });
    const corners = [[1000, 1500], [7000, 1500], [7000, 6500], [1000, 6500]].map(([x, y]) => ({ x, y }));
    const walls = corners.map((start, i) => thing(i + 3, { type: "wall", start, end: corners[(i + 1) % 4], thickness: 200, height: 2500 }));
    await drop(page, JSON.stringify({ ...file, storeys: [], objects: [onRect(file, 1, "plot_boundary", null, 0, 0, 8000, 8000), ...walls] }));
    await page.setViewportSize({ width: 1360, height: 830 });
    await page.getByRole("button", { name: "House", exact: true }).first().click();
    await sleep(300);
    await page.keyboard.press("p");
    const { at, zoom } = await plot(page);
    await page.mouse.click(at.left + 3000 * zoom, at.top + 3000 * zoom);
    await page.locator(".roof-fact").first().waitFor();
    const facts = await page.locator(".roof-fact").allInnerTexts();
    check("the panel says how high and how large", /\d m above/.test(facts[0]) && /^\d+(\.\d+)? m²/.test(facts[1]), facts);
    await page.keyboard.press("Escape");
    await until("the roof to be saved", async () => (await stored(page)).some((d) => d.objects === 6));

    /** How much redder than blue the middle of the house is, as a share. */
    const red = async () => {
      const { mean: [r, , b] } = await look(0.42, 0.42, 0.16, 0.16);
      return (r - b) / r;
    };
    const floor = (name) => page.locator(".view3d-floors").getByRole("button", { name, exact: true });
    const show = async () => {
      await page.keyboard.press("3");
      await opened();
      await ready();
    };
    await show();
    if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
    const on = await red();
    check("tiles on the house", on > 0.3, on);
    await floor("Ground floor").click();
    await sleep(500);
    await ready();
    const off = await red();
    check("the roof comes off", off < on - 0.15, [on, off]);
    await floor("Whole house").click();
    await sleep(500);
    await ready();
    check("and goes on again", Math.abs((await red()) - on) < 0.05);
    await rests();
    await close();

    await page.reload();
    await page.waitForSelector("svg.plan .obj.roof", { state: "attached" });
    await show();
    const again = await red();
    check("it is kept", Math.abs(again - on) < 0.08, [on, again]);
    check("no errors", errors.length === 0, errors);
  },
  /** What is selected slides out from under its panel, and nothing else does. */
  async reveal(context) {
    const viewport = { width: 1360, height: 830 };
    const fresh = async () => smallGarden(await context.browser().newContext({ viewport, serviceWorkers: "block" }));
    // the Apple Tree: 4 m across, its middle at 6.8, 2.7 m
    const tree = ({ at, zoom }) => ({ left: at.left + 4800 * zoom, right: at.left + 8800 * zoom, top: at.top + 700 * zoom, bottom: at.top + 4700 * zoom });
    const page = await fresh();
    const before = await plot(page);
    await pick(page, 6800, 2700);
    check("not between two clicks", still(before, await plot(page)));
    await sleep(SETTLED);
    const panel = await page.locator(".inspector").boundingBox();
    const after = await plot(page);
    check("the tree is beside its panel", tree(after).right <= panel.x - 11 && tree(after).right > panel.x - 14, [tree(after), panel]);
    check("the zoom and height stay", after.zoom === before.zoom && Math.abs(after.at.top - before.at.top) < 1, after);
    await page.locator(".inspector .tiles input").first().fill("4.2 m");
    await page.keyboard.press("Enter");
    await sleep(SETTLED);
    check("typing a size doesn't slide", still(after, await plot(page)));
    await page.context().close();

    const other = await fresh();
    await pick(other, 1250, 3900);
    await sleep(SETTLED);
    check("what is in view stays", still(before, await plot(other)));
    await other.keyboard.press("Escape");
    // pressed, held and dragged in one go
    const [x, y] = [before.at.left + 6800 * before.zoom, before.at.top + 2700 * before.zoom];
    await other.mouse.move(x, y);
    await other.mouse.down();
    await sleep(SETTLED);
    check("nor while the button is held", still(before, await plot(other)));
    await other.mouse.move(x - 100, y, { steps: 5 });
    check("nor in a drag", still(before, await plot(other)));
    await other.mouse.up();
    await sleep(SETTLED);
    const [there, box] = [await plot(other), await other.locator(".inspector").boundingBox()];
    check("but once let go", tree(there).right - 100 <= box.x - 10, [tree(there), box]);
    await other.context().close();

    // a double-click takes the whole run of walls, under the panel or not
    const walls = await fresh();
    await walls.getByRole("button", { name: "House", exact: true }).first().click();
    await walls.keyboard.press("w");
    for (const [wx, wy] of [[1000, 200], [1330, 200], [1330, 600]]) await walls.mouse.click(wx, wy);
    await walls.keyboard.press("Enter");
    await walls.keyboard.press("Escape");
    await walls.keyboard.press("Escape");
    await sleep(SETTLED);
    const drawn = await plot(walls);
    // where the panel opens on the first of the two clicks
    await walls.mouse.click(1330, 550, { delay: 40 });
    await sleep(400); // slowly
    await walls.mouse.down({ clickCount: 2 });
    await walls.mouse.up({ clickCount: 2 });
    await sleep(100);
    check("both walls are picked", (await walls.locator(".multi-count").innerText()).startsWith("2 "));
    await sleep(SETTLED);
    const moved = (await plot(walls)).at.left - drawn.at.left;
    const side = await walls.locator(".inspector").boundingBox();
    check("and come out from under the panel", moved < -50 && 1330 + moved < side.x - 5, [moved, side]);
    await walls.context().close();

    // nothing moves under a hand that is still at work
    const busy = await fresh();
    await busy.keyboard.press("g");
    for (const [px, py] of [[1050, 700], [1000, 740]]) {
      await busy.mouse.click(px, py);
      await sleep(SETTLED);
      check("planting goes on where it was", still(before, await plot(busy)));
    }
    await busy.keyboard.press("Escape");
    await busy.keyboard.press("Escape");
    await pick(busy, 6800, 2700);
    await busy.mouse.wheel(0, -120);
    await sleep(SETTLED);
    const zoomed = await plot(busy);
    const under = (x - zoomed.at.left) / zoomed.zoom;
    check("zooming keeps what is under the pointer", zoomed.zoom > before.zoom && Math.abs(under - 6800) < 20, under);
    await busy.context().close();

    // a finger that goes on to the panel at once picks nothing behind it
    const touch = await smallGarden(await context.browser().newContext({ viewport, hasTouch: true, serviceWorkers: "block" }));
    const spot = [before.at.left + 6800 * before.zoom, before.at.top + 2700 * before.zoom];
    await touch.touchscreen.tap(...spot);
    await touch.touchscreen.tap(1330, 700);
    check("the tree is still picked", (await touch.locator(".name-row input").inputValue()) === "Apple Tree");
    await touch.locator(".inspector .tiles input").first().tap();
    check("and its fields can be used", await touch.evaluate(() => !!document.activeElement.closest(".inspector")));
    await touch.context().close();

    // the same plant has a wider card in Care
    const both = await fresh();
    await pick(both, 6800, 2700);
    await sleep(SETTLED);
    await both.getByRole("button", { name: "Care", exact: true }).first().click();
    await both.waitForSelector(".plant-card");
    await sleep(SETTLED);
    const [cared, card] = [tree(await plot(both)), await both.locator(".plant-card").boundingBox()];
    check("it comes out from under that too", cared.right <= card.x - 11, [cared, card]);
    await both.context().close();

    for (const size of PHONES) {
      const phone = await smallGarden(await onPhone(context, size));
      await phone.getByRole("button", { name: "House", exact: true }).first().click();
      await phone.locator(".phone-tools").getByRole("button", { name: "Rooms" }).click();
      await phone.getByRole("button", { name: /^Stairs/ }).first().click();
      await sleep(200);
      const { plan } = await plot(phone);
      const bottom = (await phone.locator(".phone-tools").boundingBox()).y;
      const low = Math.min(plan.bottom, bottom) - 60;
      const was = await plot(phone);
      await phone.mouse.click(size.width / 2, low);
      await phone.waitForSelector(".inspector");
      await sleep(SETTLED);
      const now = await plot(phone);
      const sheet = await phone.locator(".inspector").boundingBox();
      const middle = low + now.at.top - was.at.top;
      check(`stairs show above the sheet at ${size.width}`, middle < sheet.y - 5 && middle > plan.top, [middle, sheet, plan]);
      await phone.context().close();
    }

    const care = await smallGarden(await onPhone(context));
    await care.getByRole("button", { name: "Care", exact: true }).first().click();
    await care.locator(".week-card").getByRole("button", { name: "Close" }).click({ timeout: 1000 }).catch(() => {});
    await sleep(200);
    const seen = await plot(care);
    await care.mouse.click(seen.at.left + 6800 * seen.zoom, seen.at.top + 2700 * seen.zoom);
    await care.waitForSelector(".plant-card");
    await sleep(SETTLED);
    const [shown, sheet] = [tree(await plot(care)), await care.locator(".plant-card").boundingBox()];
    check("a plant's card in Care leaves it in view", shown.bottom <= sheet.y - 11 && shown.top >= seen.plan.top, [shown, sheet]);
    await care.context().close();
  },

  /** Properties say everything they did, shortly: name, sizes first, Delete in reach. */
  async panel(context) {
    const arrange = ["Arrange", "Bring forward", "Bring to front", "Delete", "Duplicate", "Locked", "Name", "Send backward", "Send to back"];
    const says = {
      tree: [...arrange, "Height", "In this plan", "Spread"],
      bed: [...arrange, "Area", "Edges", "Type"],
      path: [...arrange, "Edges", "Length", "Width"],
      stairs: [...arrange, "L-shaped", "Layer", "Rotation", "Step depth", "Steps", "Straight", "U-shaped", "Width"],
      roof: [...arrange, "Flat", "Felt", "Gable", "Hip", "Layer", "Length", "Metal", "Overhang", "Pitch", "Rotation", "Single slope", "Slate", "Tiles", "Turn the ridge", "Width"],
    };
    const page = await smallGarden(context);
    await page.setViewportSize({ width: 1360, height: 830 });
    await sleep(300);
    const read = () =>
      page.locator(".inspector").evaluate((el) =>
        [...el.querySelectorAll("label, .stat-label, button, h3")].map((e) => (e.innerText.trim() || e.getAttribute("aria-label")).split("\n")[0]).sort(),
      );
    const all = async (name) => {
      const [now, want] = [await read(), [...says[name]].sort()];
      check(`${name}: nothing is lost`, JSON.stringify(now) === JSON.stringify(want), now);
      const [panel, title] = [await page.locator(".inspector").boundingBox(), await page.locator(".hero").boundingBox()];
      check(`${name}: a small picture`, title.width === 36 && title.height === 36, title);
      const action = await page.locator(".selection-actions").boundingBox();
      check(`${name}: Delete is last`, action.y + action.height <= panel.y + panel.height + 1);
      return panel;
    };
    const kind = async () => ((await page.locator(".subtitle").count()) ? page.locator(".subtitle").innerText() : "");
    await pick(page, 6800, 2700);
    const panel = await all("tree");
    const last = await page.locator(".tiles .field").last().boundingBox();
    check("the sizes are at the top", last.y + last.height <= panel.y + 130, last);
    check("a plant's kind", (await kind()) === "Plant · Fruit trees", await kind());
    await sleep(SETTLED);
    await pick(page, 1250, 3900);
    await all("bed");
    check("a bed called Bed says so once", (await kind()) === "");
    await page.locator(".name-row input").fill("Herbs");
    await page.keyboard.press("Enter");
    await sleep(200);
    check("a bed with a name says what it is", (await kind()) === "Bed", await kind());
    await pick(page, 6500, 4800);
    await all("path");
    await page.getByRole("button", { name: "House", exact: true }).first().click();
    await page.keyboard.press("s");
    await page.mouse.click(700, 500);
    await sleep(300);
    await all("stairs");
    await page.keyboard.press("Escape");
    await page.keyboard.press("p");
    await page.mouse.move(420, 560);
    await page.mouse.down();
    await page.mouse.move(520, 640, { steps: 4 });
    await page.mouse.up();
    await sleep(300);
    await all("roof");

    for (const size of PHONES) {
      const phone = await smallGarden(await onPhone(context, size));
      await pick(phone, 1250, 3900);
      await phone.getByRole("button", { name: "House", exact: true }).first().click();
      await phone.locator(".phone-tools").getByRole("button", { name: "Rooms" }).click();
      await phone.getByRole("button", { name: /^Stairs/ }).first().click();
      await phone.mouse.click(size.width / 2, 200);
      await phone.waitForSelector(".inspector");
      await sleep(200);
      const [sheet, bin] = [await phone.locator(".inspector").boundingBox(), await phone.getByRole("button", { name: "Delete" }).boundingBox()];
      check(`Delete is in reach at ${size.width}`, bin.height >= 44 && bin.y > sheet.y && bin.y + bin.height <= sheet.y + sheet.height, [sheet, bin]);
      for (const field of await phone.locator(".inspector .tiles input").all()) {
        await field.focus();
        await sleep(50);
        const f = await field.boundingBox();
        check("a field being typed in isn't behind it", f.y >= sheet.y && f.y + f.height <= bin.y, [f, bin]);
      }
      await phone.context().close();
    }
  },

  /** On a wide screen properties have a place of their own, like Layers and Print. */
  async docked(context) {
    const page = await smallGarden(context);
    const box = (name) => page.locator(name).first().boundingBox();
    for (const [width, height, docks] of [[1280, 720, true], [1920, 1080, true], [1279, 720, false], [1024, 768, false]]) {
      await page.keyboard.press("Escape");
      const before = await sized(page, width, height);
      const compass = await box(".compass-wrap");
      await pick(page, 1250, 3900);
      await sleep(SETTLED);
      const [after, panel, now] = [await plot(page), await box(".inspector"), await box(".compass-wrap")];
      const at = `at ${width}`;
      check(`the plan stays ${at}`, still(before, after) && JSON.stringify(before.plan) === JSON.stringify(after.plan), [before, after]);
      check(`288 px at the right ${at}`, panel.width === 288 && panel.x + 288 === after.plan.right && panel.y === after.plan.top, panel);
      const bottom = panel.y + panel.height;
      if (docks) {
        check(`it is as high as the plan ${at}`, Math.abs(bottom - after.plan.bottom) < 1, [panel, after.plan]);
        check(`the compass stands beside it ${at}`, now.x + now.width <= panel.x, [now, panel]);
      } else {
        check(`it ends above the compass ${at}`, bottom <= now.y, [now, panel]);
        check(`which stays ${at}`, now.x === compass.x, [now, compass]);
      }
    }
    await sized(page, 1360, 830);
    for (const [name, card] of [["Layers", ".layers-card"], ["Garden list", ".list-card"], ["Print", ".print-card"]]) {
      const button = page.locator(".top-bar").getByRole("button", { name, exact: true });
      await button.click();
      await sleep(200);
      const [over, under, compass] = [await box(card), await box(".inspector"), await box(".compass-wrap")];
      const covers = over.x <= under.x && over.y <= under.y && over.y + over.height >= under.y + under.height - 1;
      check(`${name} covers the properties`, covers && compass.x + compass.width <= over.x, [over, under, compass]);
      const top = await page.evaluate(([x, y]) => document.elementFromPoint(x, y).closest(".card").className, [under.x + 100, under.y + 30]);
      check(`${name} is on top`, top.includes(card.slice(1)), top);
      await button.click();
      await sleep(200);
      check(`properties are back after ${name}`, (await page.locator(card).count()) === 0 && (await page.locator(".inspector").isVisible()));
    }
  },

  /** A plan that is out of sight has a button that brings it back. */
  async lost(context) {
    const phone = await visit(await onPhone(context));
    const button = (page) => page.getByRole("button", { name: "Show the plan" });
    check("an empty design has nothing to show", (await button(phone).count()) === 0);
    await phone.context().close();
    for (const page of [await smallGarden(await onPhone(context)), await smallGarden(context)]) {
      const small = page.viewportSize().width < 500;
      check("a plan in sight needs no button", (await button(page).count()) === 0);
      for (const [part, how] of [["House", 1], ["Garden", 1], ["Care", -1]]) {
        await page.getByRole("button", { name: part, exact: true }).first().click();
        await sleep(200);
        await pan(page, how * 380, 0);
        for (let i = 0; i < 3; i++) await pan(page, how * (small ? 180 : 500), 0);
        const box = await button(page).boundingBox();
        check(`${part}: big enough to tap`, box.height >= (small ? 44 : 32), box);
        await button(page).click();
        await sleep(200);
        const seen = await plot(page);
        check(`${part}: the whole plan is back`, within(seen.at, seen.plan), seen);
        check(`${part}: and the button gone`, (await button(page).count()) === 0);
      }
    }
    // a sheet or panel doesn't hide it
    for (const size of PHONES) {
      const page = await smallGarden(await onPhone(context, size));
      for (let i = 0; i < 4; i++) await pan(page, 0, 200);
      await page.getByRole("button", { name: "List" }).click();
      await sleep(200);
      await button(page).click();
      await sleep(200);
      const [seen, sheet] = [await plot(page), await page.locator(".list-card").boundingBox()];
      check("it shows above an open sheet", within(seen.at, { ...seen.plan, bottom: sheet.y }), [seen, sheet]);
      await page.context().close();
    }
  },
};

/** A Hub with one valve and one sensor, that counts what it is asked. */
function standInHub() {
  const asked = [];
  const streams = new Set();
  const device = (id, more) => ({ id, name: id, model: "", brand: "demo", readings: [], state: "kept", last: [], switch: null, ...more });
  const devices = [
    device("v1", { switch: { kind: "valve", state: "off", minutes: 10, run_ends: null, changed: 1 } }),
    device("s1", { readings: ["moisture"], last: [["moisture", 30, Date.now() - 60000]] }),
  ];
  const server = http.createServer((req, res) => {
    const allow = { "access-control-allow-origin": "*", "access-control-allow-headers": "*", "access-control-allow-methods": "*" };
    if (req.method === "OPTIONS") return res.writeHead(204, allow).end();
    const name = new URL(req.url, "http://x").pathname;
    asked.push(name);
    if (name === "/api/live") {
      res.writeHead(200, { ...allow, "content-type": "text/event-stream" });
      res.write(": hello\n\n");
      streams.add(res);
      return req.on("close", () => streams.delete(res));
    }
    const body =
      name === "/api/devices" ? devices
      : name === "/api/info" ? { name: "Loma Hub", version: "test", paired: true, features: ["switches"], remote: null }
      : name.endsWith("/history") ? [[Date.now() - 7200000, 30], [Date.now() - 3600000, 35]]
      : [];
    const answer = () => res.writeHead(200, { ...allow, "content-type": "application/json" }).end(JSON.stringify(body));
    if (name.endsWith("/history")) setTimeout(answer, hub.slow);
    else answer();
  });
  const hub = { slow: 0 };
  return new Promise((r) =>
    server.listen(0, "127.0.0.1", () =>
      r(Object.assign(hub, {
        address: `http://127.0.0.1:${server.address().port}`,
        count: (end) => asked.filter((p) => p.endsWith(end)).length,
        listening: () => streams.size > 0,
        send: (event, data) => streams.forEach((s) => s.write(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`)),
        close: () => (server.closeAllConnections(), server.close()),
      })),
    ),
  );
}

function serve() {
  const server = http.createServer((req, res) => {
    const name = decodeURIComponent(new URL(req.url, "http://x").pathname);
    if (name === "/blank") return res.writeHead(200, { "content-type": "text/html" }).end("blank");
    const file = path.join(DIST, name.endsWith("/") ? name + "index.html" : name);
    if (!file.startsWith(DIST) || !fs.existsSync(file)) return res.writeHead(404).end();
    res.writeHead(200, { "content-type": TYPES[path.extname(file)] || "application/octet-stream" });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((r) => server.listen(0, "127.0.0.1", () => r(server)));
}

(async () => {
  const only = process.argv.slice(2);
  const server = await serve();
  base = `http://127.0.0.1:${server.address().port}/`;
  const browser = await chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {});
  let failed = 0;
  // 3D keeps every processor busy without a graphics chip, and the others count on quick answers
  const last = ([name]) => ["natural", "plants", "home", "roof"].includes(name);
  const one = async ([name, run]) => {
    const context = await browser.newContext({ viewport: { width: 1360, height: 830 }, serviceWorkers: "block" });
    context.setDefaultTimeout(8000);
    try {
      await run(context);
      console.log(`ok    ${name}`);
    } catch (e) {
      failed++;
      console.log(`FAIL  ${name}: ${String(e.message).split("\n")[0]}`);
    }
    // a 3D page left open would go on drawing beside the next check
    if (last([name])) await Promise.all(browser.contexts().map((c) => c.close()));
  };
  const chosen = Object.entries(checks).filter(([name]) => !only.length || only.includes(name));
  await Promise.all(chosen.filter((c) => !last(c)).map(one));
  for (const c of chosen.filter(last)) await one(c);
  await browser.close();
  server.close();
  process.exit(failed ? 1 : 0);
})();
