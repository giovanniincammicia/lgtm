const DIFF = [
  "1+Webhooks are sent by a worker, up to 6 times each:",
  "1+    python -m parcel.worker",
  "0+CREATE TABLE IF NOT EXISTS deliveries (",
  "0+    id INTEGER PRIMARY KEY,",
  "0+    webhook_id INTEGER NOT NULL REFERENCES webhooks(id),",
  "0+    event TEXT NOT NULL,",
  "0+    body BLOB NOT NULL,",
  "0+    state TEXT NOT NULL DEFAULT 'pending',",
  "0+    attempts INTEGER NOT NULL DEFAULT 0,",
  "0+    next_attempt_at REAL NOT NULL,",
  "0+    last_status INTEGER",
  "0+);",
  "0+CREATE INDEX IF NOT EXISTS deliveries_due ON deliveries (state, next_attempt_at);",
  "2-from parcel.webhooks import deliver",
  "2+from parcel.webhooks import enqueue",
  "2-    deliver(conn, order[\"shop_id\"], \"order.shipped\", {\"id\": order[\"id\"], \"total_cents\": order[\"total_cents\"]})",
  "2+    enqueue(conn, order[\"shop_id\"], \"order.shipped\", {\"id\": order[\"id\"], \"total_cents\": order[\"total_cents\"]})",
  "1+import time",
  "1+MAX_ATTEMPTS = 6",
  "1+FIRST_DELAY = 30",
  "2-def deliver(conn: sqlite3.Connection, shop_id: int, event: str, payload: dict) -> None:",
  "2-    \"\"\"Sends the event once to each enabled webhook of the shop.\"\"\"",
  "2+def enqueue(conn: sqlite3.Connection, shop_id: int, event: str, payload: dict) -> None:",
  "2+    \"\"\"Queues the event for each enabled webhook of the shop; the worker sends it.\"\"\"",
  "1-    hooks = conn.execute(\"SELECT * FROM webhooks WHERE shop_id = ? AND enabled = 1\", (shop_id,))",
  "1-    for hook in hooks:",
  "1-        status = http.post(hook[\"url\"], body, {\"X-Parcel-Signature\": sign(hook[\"secret\"], body)})",
  "1-        if status >= 300:",
  "1-            log.warning(\"webhook %s answered %s\", hook[\"id\"], status)",
  "1+    hooks = conn.execute(\"SELECT id FROM webhooks WHERE shop_id = ? AND enabled = 1\", (shop_id,)).fetchall()",
  "1+    with conn:",
  "1+        conn.executemany(",
  "1+            \"INSERT INTO deliveries (webhook_id, event, body, next_attempt_at) VALUES (?, ?, ?, ?)\",",
  "1+            [(hook[\"id\"], event, body, time.time()) for hook in hooks],",
  "1+        )",
  "1+def backoff(attempts: int) -> int:",
  "1+    \"\"\"Seconds to wait after this many failed attempts: 30 s, 1 min, 2 min, 4 min...\"\"\"",
  "1+    return FIRST_DELAY * 2**attempts",
  "1+def send_due(conn: sqlite3.Connection, now: float) -> int:",
  "1+    \"\"\"Sends every delivery that is due. Returns how many it tried.\"\"\"",
  "1+    due = conn.execute(",
  "1+        \"SELECT deliveries.*, webhooks.url, webhooks.secret FROM deliveries\"",
  "1+        \" JOIN webhooks ON webhooks.id = deliveries.webhook_id\"",
  "1+        \" WHERE state = 'pending' AND next_attempt_at <= ? ORDER BY next_attempt_at\",",
  "1+        (now,),",
  "1+    ).fetchall()",
  "1+    for d in due:",
  "1+        send_one(conn, d, now)",
  "1+    return len(due)",
  "1+def send_one(conn: sqlite3.Connection, d: sqlite3.Row, now: float) -> None:",
  "1+    headers = {\"X-Parcel-Signature\": sign(d[\"secret\"], d[\"body\"])}",
  "1+    status = http.post(d[\"url\"], d[\"body\"], headers)",
  "1+    attempts = d[\"attempts\"] + 1",
  "1+    if status < 300:",
  "1+        state = \"delivered\"",
  "1+    elif attempts > MAX_ATTEMPTS:",
  "1+        state = \"failed\"",
  "1+    else:",
  "1+        state = \"pending\"",
  "1+    log.info(\"delivery %s to %s with %s: %s\", d[\"id\"], d[\"url\"], headers, status)",
  "1+    with conn:",
  "1+        conn.execute(",
  "1+            \"UPDATE deliveries SET state = ?, attempts = ?, last_status = ?, next_attempt_at = ? WHERE id = ?\",",
  "1+            (state, attempts, status, now + backoff(attempts), d[\"id\"]),",
  "1+        )",
  "1+import time",
  "1+from parcel.db import connect",
  "1+from parcel.webhooks import send_due",
  "1+IDLE_SECONDS = 5",
  "1+def main() -> None:",
  "1+    \"\"\"Run one or more of these next to the API: `python -m parcel.worker`.\"\"\"",
  "1+    conn = connect()",
  "1+    while True:",
  "1+        if send_due(conn, time.time()) == 0:",
  "1+            time.sleep(IDLE_SECONDS)",
  "1+if __name__ == \"__main__\":",
  "1+    main()",
  "3-def test_sends_to_each_enabled_webhook(monkeypatch):",
  "3+def shop(monkeypatch, *replies):",
  "3-    conn.execute(\"INSERT INTO webhooks (shop_id, url, secret, enabled) VALUES (1, 'https://b.example', 's', 0)\")",
  "3-    sent = []",
  "3-    monkeypatch.setattr(http, \"post\", lambda url, body, headers: sent.append(url) or 200)",
  "3-    webhooks.deliver(conn, 1, \"order.shipped\", {\"id\": 7})",
  "3-    assert sent == [\"https://a.example\"]",
  "3+    answers = iter(replies)",
  "3+    monkeypatch.setattr(http, \"post\", lambda url, body, headers: next(answers))",
  "3+    webhooks.enqueue(conn, 1, \"order.shipped\", {\"id\": 7})",
  "3+    return conn",
  "3+def test_a_delivery_that_works_is_sent_once(monkeypatch):",
  "3+    conn = shop(monkeypatch, 200)",
  "3+    assert webhooks.send_due(conn, 1e12) == 1",
  "3+    assert webhooks.send_due(conn, 1e12) == 0",
  "3+def test_a_failed_delivery_waits_before_the_next_attempt(monkeypatch):",
  "3+    conn = shop(monkeypatch, 503, 200)",
  "3+    webhooks.send_due(conn, 1e12)",
  "3+    assert webhooks.send_due(conn, 1e12) == 0",
  "3+    assert webhooks.send_due(conn, 1e12 + 3600) == 1",
  "3+    assert conn.execute(\"SELECT state FROM deliveries\").fetchone()[\"state\"] == \"delivered\""
];

const scene = document.getElementById("scene");
const stage = scene.querySelector(".stage");
const wall = scene.querySelector(".wall");
const $ = (q) => scene.querySelector(q);
const $$ = (q) => [...scene.querySelectorAll(q)];
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const END = 1150;
const OUT = "cubic-bezier(0.16, 1, 0.3, 1)";
const INOUT = "cubic-bezier(0.65, 0, 0.35, 1)";

const lines = DIFF.map((raw) => {
  const el = document.createElement("span");
  el.className = raw[1] === "+" ? "add" : "del";
  el.textContent = raw.slice(1);
  wall.append(el);
  return { el, section: +raw[0] };
});

let plays = [];
let now = 0;
let frame = 0;
let before = 0;

function play(el, keyframes, from, to, easing = OUT) {
  const a = el.animate(keyframes, { delay: from, duration: to - from, fill: "both", easing });
  a.pause();
  plays.push(a);
}

function build() {
  for (const a of plays) a.cancel();
  wall.classList.add("ready");
  plays = [];
  const live = !calm.matches && innerHeight >= 600;
  scene.classList.toggle("live", live);

  const box = stage.getBoundingClientRect();
  const width = box.width;
  const height = live ? box.height : innerHeight;
  const columns = width > 1100 ? 3 : width > 700 ? 2 : 1;
  const rows = Math.ceil(lines.length / columns);
  const pitch = Math.max(columns === 1 ? 17 : 15, height / rows);
  const column = width / columns;
  wall.style.fontSize = `${Math.min(pitch * 0.62, 16)}px`;
  wall.style.lineHeight = `${pitch}px`;

  const piles = $$(".pile").map((p) => p.getBoundingClientRect());
  const sizes = piles.map((_, s) => lines.filter((l) => l.section === s).length);
  const placed = piles.map(() => 0);

  lines.forEach(({ el, section }, i) => {
    el.style.width = `${column - 12}px`;
    const start = `translate(${Math.floor(i / rows) * column + 6}px, ${(i % rows) * pitch}px)`;
    el.style.transform = start;
    if (!live) return;
    const pile = piles[section];
    const n = placed[section]++;
    const step = Math.min((pile.height - 8) / sizes[section], 7);
    const scale = Math.min((pile.width - 8) / column, 1);
    const end = `translate(${pile.left - box.left + 4}px, ${pile.top - box.top + 4 + n * step}px) scale(${scale}, ${(step * 0.8) / pitch})`;
    const at = 415 + section * 55 + (n / sizes[section]) * 60;
    play(el, [{ transform: start }, { transform: end }], at, at + 130, INOUT);
  });
  if (!live) return;

  const gone = { opacity: 0, visibility: "hidden" };
  const here = { opacity: 1, visibility: "visible" };
  play(wall, [{ opacity: 0.2 }, { opacity: 1 }], 85, 165);
  for (const el of [$(".top"), $(".hero")]) play(el, [{ ...here, transform: "none" }, { ...gone, transform: "translateY(-60px)" }], 25, 90, "ease-in");

  const captions = $$(".captions li");
  const cues = [140, 415, 810, 1000, END + 1];
  captions.forEach((el, i) => {
    play(el, [{ visibility: "hidden", clipPath: "inset(0 100% 0 0)" }, { visibility: "visible", clipPath: "inset(0 0% 0 0)" }], cues[i], cues[i] + 45);
    if (i < captions.length - 1) {
      const a = el.animate([here, gone], { delay: cues[i + 1] - 20, duration: 25, fill: "forwards" });
      a.pause();
      plays.push(a);
    }
  });

  $$(".parts li").forEach((el, i) => {
    const at = 590 + i * 55;
    play(el.querySelector(".pile"), [{ borderColor: "transparent" }, {}], at - 130, at - 50);
    play(el.querySelector(".words"), [{ opacity: 0, transform: "translateX(-32px)" }, { opacity: 1, transform: "none" }], at, at + 50);
    if (i !== 1) play(el.querySelector(".words"), [{ color: "var(--fg)" }, { color: "var(--muted)" }], 820, 860);
  });
  play($(".parts"), [{ "--pick": 0 }, { "--pick": 1 }], 820, 860);

  play($(".panel"), [{ ...gone, clipPath: "inset(0 100% 0 0 round 10px)" }, { ...here, clipPath: "inset(0 0% 0 0 round 10px)" }], 820, 870);
  $$(".panel [data-draw]").forEach((el, i) => {
    const shut = el.dataset.draw === "left" ? "inset(-12px -12px -12px 100%)" : "inset(-12px 100% -12px -12px)";
    play(el, [{ clipPath: shut }, { clipPath: "inset(-12px -12px -12px -12px)" }], 860 + i * 20, 888 + i * 20, "ease-out");
  });
  play($(".crash"), [{ opacity: 0 }, { opacity: 1 }], 1005, 1030);
  play($(".finding"), [{ ...gone, transform: "translateY(48px)" }, { ...here, transform: "none" }], 1015, 1070);
  seek(target());
}

function target() {
  const r = scene.getBoundingClientRect();
  return Math.min(Math.max(-r.top / (r.height - innerHeight), 0), 1) * END;
}

function seek(t) {
  now = t;
  for (const a of plays) a.currentTime = t;
}

function follow(time) {
  const elapsed = Math.min(time - before, 50);
  before = time;
  frame = 0;
  const to = target();
  if (Math.abs(to - now) < 0.3) return seek(to);
  seek(now + (to - now) * (1 - Math.exp(-elapsed / 84)));
  frame = requestAnimationFrame(follow);
}

addEventListener("scroll", () => {
  if (plays.length && !frame) frame = requestAnimationFrame(follow);
}, { passive: true });

let last = "";
function rebuild() {
  // Phone browsers resize the height whenever their toolbar hides.
  const key = `${innerWidth} ${calm.matches} ${innerWidth > 700 ? innerHeight : ""}`;
  if (key !== last) {
    build();
    lay();
    shown.length = 0;
    wake();
  }
  last = key;
}
addEventListener("resize", rebuild);
calm.addEventListener("change", rebuild);
document.fonts.ready.then(rebuild);

const html = document.documentElement;
const find = (q) => document.querySelector(q);
const statement = find(".statement");
const app = find(".app");
const appShot = app.querySelector("img");
const box = app.querySelector(".box");
const says = [...app.querySelectorAll(".says > *")];
const hold = find(".hold");
const drag = find(".drag");
const wipe = find(".wipe");
const range = wipe.querySelector("input");
const inbox = find("#inbox .shot");
const post = find("#post .tile img");
const clamp = (v) => Math.min(Math.max(v, 0), 1);
const ease = (v) => v < 0.5 ? 4 * v ** 3 : 1 - (-2 * v + 2) ** 3 / 2;
let moving = false;

function lay() {
  moving = !calm.matches && innerHeight >= 600;
  html.classList.toggle("moving", moving);
  hold.style.setProperty("--tall", `${drag.offsetHeight}px`);
  if (!moving) {
    for (const el of [appShot, inbox, post, ...says]) el.removeAttribute("style");
    setWipe(62);
    return;
  }

  const { width, height } = statement.querySelector(".pin").getBoundingClientRect();
  const columns = width > 1100 ? 3 : width > 700 ? 2 : 1;
  const rows = Math.ceil(DIFF.length / columns);
  const pitch = Math.max(columns === 1 ? 17 : 15, height / rows);
  const size = Math.min(pitch * 0.62, 16);
  const column = width / columns;
  const code = statement.querySelector(".code");
  code.style.fontSize = `${size}px`;
  code.style.lineHeight = `${pitch}px`;
  const ruler = document.createElement("span");
  ruler.textContent = "0".repeat(100);
  code.replaceChildren(ruler);
  const letter = ruler.getBoundingClientRect().width / 100;
  let bars = "";
  code.replaceChildren(...DIFF.map((raw, i) => {
    const x = Math.floor(i / rows) * column + 6;
    const y = (i % rows) * pitch;
    const el = document.createElement("span");
    el.className = raw[1] === "+" ? "add" : "del";
    el.textContent = raw.slice(1);
    Object.assign(el.style, { left: `${x}px`, top: `${y}px`, width: `${column - 12}px` });
    for (const word of raw.slice(2).matchAll(/\S+/g)) {
      const from = (word.index + 1) * letter;
      const long = Math.min(word[0].length * letter - 2, column - 14 - from);
      if (long > 2) bars += `M${x + from} ${y + pitch * 0.3}h${long}v${pitch * 0.4}h${-long}z`;
    }
    return el;
  }));
  statement.querySelector("path").setAttribute("d", bars);
}

const through = (el, pinned) => {
  const r = el.getBoundingClientRect();
  const top = parseFloat(getComputedStyle(pinned).top) || 0;
  return clamp((top - r.top) / (r.height - pinned.offsetHeight));
};
const rising = (el, over) => clamp((innerHeight - el.closest("section").getBoundingClientRect().top) / (innerHeight * over));
const aim = () => [
  through(statement, statement.querySelector(".pin")),
  through(app, app.querySelector(".pin")),
  innerWidth > 760 ? through(hold, drag) : clamp((0.65 - drag.getBoundingClientRect().top / innerHeight) / 0.5),
  rising(inbox, 0.7),
  rising(post, 0.9),
];

function setWipe(x) {
  range.value = x;
  wipe.style.setProperty("--x", `${x}%`);
  drag.classList.toggle("after", x >= 50);
}

// Scroll moves the comparison on from wherever a hand left it, so it never jumps.
let held = { at: 0, x: 0 };
let wiped = 0;
function compare(p) {
  wiped = p;
  if (p < 0.01) held = { at: 0, x: 0 };
  if (p <= held.at) setWipe(held.at ? held.x * p / held.at : 0);
  else setWipe(held.x + (100 - held.x) * (p - held.at) / (1 - held.at));
}
range.addEventListener("input", () => {
  held = { at: wiped, x: +range.value };
  setWipe(held.x);
});

const VIEWS = [[1, 0, 0], [1.75, 0, 0.12], [1.6, 0.34, 0.12], [1.9, 1, 0.14]];
// The left, top, right and bottom edges of what each view describes, as parts of the screenshot.
const COLUMNS = [[0, 0, 1, 1], [0.0305, 0.178, 0.1805, 1], [0.1805, 0.178, 0.7, 1], [0.7, 0.178, 1, 1]];
function zoom(p) {
  const at = p * 4;
  const i = Math.min(Math.floor(at), 3);
  const mix = i < 3 ? ease(clamp((at - i - 0.55) / 0.45)) : 0;
  const a = VIEWS[i];
  const b = VIEWS[Math.min(i + 1, 3)];
  const scale = a[0] + (b[0] - a[0]) * mix;
  const shift = (k) => {
    const from = a[k] * (a[0] - 1);
    return -100 * (from + (b[k] * (b[0] - 1) - from) * mix);
  };
  appShot.style.transform = `translate(${shift(1)}%, ${shift(2)}%) scale(${scale})`;
  const [left, top, right, bottom] = COLUMNS[i].map((v, k) => {
    const edge = v + (COLUMNS[Math.min(i + 1, 3)][k] - v) * mix;
    return edge * scale * 100 + shift(k % 2 ? 2 : 1);
  });
  box.style.inset = [top, 100 - right, 100 - bottom, left].map((v) => `max(8px, ${v}%)`).join(" ");
  box.style.opacity = i ? 1 : mix;
  const shown = mix > 0.5 ? i + 1 : i;
  says.forEach((el, k) => {
    el.style.visibility = k === shown ? "visible" : "hidden";
    el.style.clipPath = k === shown && k > i ? `inset(0 ${(2 - mix * 2) * 100}% 0 0)` : "";
  });
}

const shown = [];
function draw([turn, tour, wipeAt, inboxAt, postAt], changed) {
  if (changed[0]) {
    const at = clamp((turn - 0.2) / 0.6);
    statement.style.setProperty("--line-at", `${at * 100}%`);
    const beam = statement.querySelector(".beam");
    beam.style.transform = `translateY(${at * 100}vh)`;
    beam.style.opacity = at > 0 && at < 1 ? 1 : 0;
  }
  if (changed[1]) innerWidth > 760 ? zoom(tour) : appShot.style.transform = "";
  if (changed[2]) compare(wipeAt);
  if (changed[3]) inbox.style.transform = `perspective(1600px) rotateX(${(1 - inboxAt) * 14}deg) scale(${0.9 + inboxAt * 0.1})`;
  if (changed[4]) post.style.transform = `translateY(${(1 - postAt) * 45}%)`;
}

let tickId = 0;
let ticked = 0;
function tick(time) {
  tickId = 0;
  if (!moving) return;
  const pull = 1 - Math.exp(-Math.min(time - ticked, 50) / 84);
  ticked = time;
  const changed = aim().map((goal, k) => {
    if (shown[k] === goal) return false;
    const gap = goal - (shown[k] ?? goal);
    shown[k] = Math.abs(gap) < 0.0005 ? goal : shown[k] + gap * pull;
    return true;
  });
  draw(shown, changed);
  if (changed.some(Boolean)) wake();
}
function wake() {
  if (!tickId) tickId = requestAnimationFrame(tick);
}
addEventListener("scroll", wake, { passive: true });
drag.querySelector("img").addEventListener("load", () => hold.style.setProperty("--tall", `${drag.offsetHeight}px`));

const eye = document.querySelector(".eye");
const pupil = eye.querySelector(".pupil");
if (!calm.matches) addEventListener("pointermove", (e) => {
  const r = eye.getBoundingClientRect();
  if (r.bottom < 0 || r.top > innerHeight) return;
  const x = e.clientX - (r.left + r.width / 2);
  const y = e.clientY - (r.top + r.height / 2);
  const far = Math.hypot(x, y) || 1;
  const reach = Math.min(far / 400, 1) * 18;
  pupil.style.transform = `translate(${(x / far) * reach}px, ${(y / far) * reach}px)`;
}, { passive: true });

const ua = navigator.userAgent;
const phone = /Android|iPhone|iPad/.test(ua) || (navigator.maxTouchPoints > 1 && /Mac/.test(ua));
const os = phone ? null : /Mac/.test(ua) ? ["macOS", "macos"] : /Windows/.test(ua) ? ["Windows", "windows"] : /Linux/.test(ua) ? ["Linux", "linux"] : null;
if (os) {
  for (const button of document.querySelectorAll(".install")) {
    button.querySelector("span").textContent = `Install on ${os[0]}`;
    button.querySelector("use").setAttribute("href", `#i-${os[1]}`);
    button.href = `#${os[1]}`;
  }
}
