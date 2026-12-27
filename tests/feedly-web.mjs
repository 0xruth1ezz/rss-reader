// Exercise the same fixed page function WebView2 runs, with an in-memory reader.
import { strict as assert } from "node:assert";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { setImmediate } from "node:timers/promises";

const source = readFileSync(new URL("../src/feedly/write.js", import.meta.url), "utf8");
const base = "!{cloud}/v3/";
const saved = "user/demo/tag/global.saved";
const tag = base + "tags/" + encodeURIComponent(saved);
const key = "feed/https://example.test/rss";
const mark = (star, value) => ({ kind: "mark", ids: ["one/1+", "two"], star, value });
const subscribe = (add) => ({ kind: "subscription", folder: 'News "today"', key, add });

function fixture() {
  const calls = [];
  const articles = new Map(mark().ids.map((id) => [id, { id, unread: true }]));
  const folders = [];
  const net = {
    async GET(path) {
      if (path === base + "profile") return JSON.stringify({ id: "demo" });
      if (path === base + "collections") return JSON.stringify(folders);
      throw Error("unexpected GET");
    },
    async POST(path, body) {
      if (path === base + "entries/.mget") return JSON.stringify(body.map((id) => articles.get(id)));
      assert.equal(path, base + "markers");
      assert.equal(body.type, "entries");
      calls.push(body.action);
      for (const id of body.entryIds) articles.get(id).unread = body.action === "keepUnread";
      return "";
    },
    async PUT(path, { entryIds }) {
      assert.equal(path, tag);
      calls.push("save");
      for (const id of entryIds) articles.get(id).tags = [{ id: saved }];
      return "{}";
    },
    async DEL(path) {
      assert.equal(path, tag + "/one%2F1%2B%2Ctwo");
      calls.push("unsave");
      for (const entry of articles.values()) entry.tags = [];
    },
  };
  const personalcollections = {
    async askSave({ label }) {
      calls.push("create");
      const f = { id: "user/demo/category/test", label, feeds: [] };
      folders.push(f);
      return f;
    },
    async askAddFeed(id, feed) {
      assert.equal(id, folders[0].id);
      calls.push("add");
      folders[0].feeds.push(feed);
    },
    async askRemoveFeed(id, feed) {
      assert.equal(id, folders[0].id);
      calls.push("remove");
      folders[0].feeds = folders[0].feeds.filter((f) => f.id !== feed);
    },
  };
  const location = { origin: "https://feedly.com", pathname: "/i/my/me" };
  const window = {
    streets: { getUserId: () => "demo", service: (name) => ({ net, personalcollections })[name] },
  };
  window.top = window;
  let ticket = 0;
  async function run(change) {
    const job = { ticket: ++ticket, user: "demo", generation: 1, change };
    const result = runInNewContext("(" + source + ")(" + JSON.stringify(job) + ")", {
      window,
      location,
      setTimeout: (fn) => queueMicrotask(fn),
    });
    if (result) return result;
    await setImmediate();
    const slot = window[Symbol.for("NetNewsWire.currentWrite")];
    assert.equal(slot.ticket, job.ticket);
    return slot.result;
  }
  return { run, window, location, net, calls, folders, articles };
}
test("read, unread, Read Later and unsave are read back for the entire batch", async () => {
  const { run, calls } = fixture();
  for (const star of [false, true])
    for (const value of [true, false]) assert.equal(await run(mark(star, value)), 1);
  assert.deepEqual(calls, ["markAsRead", "keepUnread", "save", "unsave"]);
});
test("create and verify the personal folder, add and remove only its membership", async () => {
  const { run, calls, folders } = fixture();
  assert.equal(await run(subscribe(true)), 1);
  assert.equal(folders[0].feeds[0].id, key);
  assert.equal(await run(subscribe(true)), 1);
  assert.equal(await run(subscribe(false)), 1);
  assert.deepEqual(calls, ["create", "add", "remove"]);
});
test("same labels or foreign collections cannot direct a subscription write", async () => {
  const { run, calls, folders } = fixture();
  folders.push({ label: subscribe().folder, id: "user/other/category/test", feeds: [] });
  assert.equal(await run(subscribe(true)), 5);
  folders.push({ label: subscribe().folder, id: "user/demo/category/other", feeds: [] });
  assert.equal(await run(subscribe(true)), 5);
  assert.deepEqual(calls, []);
});
test("never write on a login page, foreign origin, missing service or changed account", async () => {
  const { run, window, location, net, calls } = fixture();
  location.origin = "https://other.test";
  assert.equal(await run(mark(false, true)), 4);
  location.origin = "https://feedly.com";
  location.pathname = "/login";
  assert.equal(await run(mark(false, true)), 4);
  location.pathname = "/i/my/me";
  net.GET = async () => ({ id: "other" });
  assert.equal(await run(mark(true, true)), 3);
  net.GET = async () => {
    window.streets.getUserId = () => "other";
    return { id: "demo" };
  };
  assert.equal(await run(mark(true, true)), 3);
  window.streets = null;
  assert.equal(await run(mark(true, true)), 4);
  assert.deepEqual(calls, []);
});
test("reject permission failures, missing entries and incorrect read-back", async () => {
  const { run, net } = fixture();
  net.POST = async () => JSON.stringify({ errorCode: 403 });
  assert.equal(await run(mark(false, true)), 2);
  net.POST = async () => [{ id: "one/1+", unread: false }];
  assert.equal(await run(mark(false, true)), 6);
  net.POST = async () => mark().ids.map((id) => ({ id, unread: true }));
  assert.equal(await run(mark(false, true)), 6);
  net.POST = async () => {
    throw Error("offline");
  };
  assert.equal(await run(mark(false, true)), 2);
});
test("a delayed read-back retries only verification", async () => {
  const { run, net, calls } = fixture();
  const post = net.POST;
  let lookups = 0;
  net.POST = async (path, body) => {
    if (path === base + "entries/.mget" && ++lookups === 1) return [];
    return post(path, body);
  };
  assert.equal(await run(mark(false, true)), 1);
  assert.equal(lookups, 2);
  assert.deepEqual(calls, ["markAsRead"]);
});
