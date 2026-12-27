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
  const prefs = {};
  const net = {
    async GET(path) {
      if (path === base + "profile") return JSON.stringify({ id: "demo" });
      if (path === base + "preferences") return JSON.stringify(prefs);
      if (path === base + "collections" || path === base + "collections?withStats=true")
        return JSON.stringify(folders);
      throw Error("unexpected GET");
    },
    async POST(path, body) {
      if (path === base + "entries/.mget") return JSON.stringify(body.map((id) => articles.get(id)));
      if (path === base + "preferences") {
        Object.assign(prefs, body);
        return "{}";
      }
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
    async askSave({ label, id }) {
      if (id) {
        const f = folders.find((f) => f.id === id);
        f.label = label;
        return f;
      }
      calls.push("create");
      const f = { id: "user/demo/category/test" + folders.length, label, feeds: [] };
      folders.push(f);
      return f;
    },
    async askRenameFeed(id, feed) {
      folders.find((f) => f.id === id).feeds.find((f) => f.id === feed.id).title = feed.title;
    },
    async askDeleteCollection(id) {
      folders.splice(
        folders.findIndex((f) => f.id === id),
        1,
      );
    },
    async askAddFeeds(id, items) {
      calls.push("copy");
      folders.find((f) => f.id === id).feeds.push(...items);
    },
    async askRemoveFeeds(id, keys) {
      calls.push("remove");
      const group = folders.find((f) => f.id === id);
      group.feeds = group.feeds.filter((f) => !keys.includes(f.id));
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
  const feeds = {
    askFeedRecommendations: async (id) => ({ recommendations: [{ id, title: "Related" }] }),
    askSearchFeeds: async (query) => [
      { id: key, title: query, website: "javascript:alert(0)", private: "omit" },
      { id: "invalid", title: "other" },
    ],
  };
  const reader = {
    askMarkStreamAsRead: async (id, options) => {
      calls.push([id, options.asOf]);
    },
  };
  const window = {
    streets: {
      getUserId: () => "demo",
      service: (name) => ({ net, personalcollections, feeds, reader })[name],
    },
  };
  window.top = window;
  let ticket = 0;
  async function run(change) {
    const job = { ticket: ++ticket, user: "demo", generation: 1, change };
    const result = runInNewContext("(" + source + ")(" + JSON.stringify(job) + ")", {
      window,
      location,
      URL,
      setTimeout: (fn) => queueMicrotask(fn),
    });
    if (result) return result;
    await setImmediate();
    const slot =
      window[
        Symbol.for(
          change.action?.op === "loadStream" ? "NetNewsWire.currentStream" : "NetNewsWire.currentWrite",
        )
      ];
    assert.equal(slot.ticket, job.ticket);
    return slot.result;
  }
  return {
    run,
    window,
    location,
    net,
    calls,
    folders,
    articles,
    personalcollections,
    prefs,
    manage: (op, params = {}) => run({ kind: "manage", action: { op, ...params } }),
  };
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

const origin = "user/demo/category/news",
  target = "user/demo/category/tech",
  other = "feed/https://example.test/2";
function sources() {
  const f = fixture();
  f.folders.push(
    {
      id: origin,
      label: "News",
      feeds: [
        { id: key, title: "Journal" },
        { id: other, title: "Two" },
      ],
    },
    { id: target, label: "Tech", feeds: [] },
  );
  return f;
}
test("discover returns only source fields even for unusual search text", async () => {
  const f = sources();
  const query = 'a")}; x //';
  assert.equal(await f.manage("search", { query }), 1);
  const result = f.window[Symbol.for("NetNewsWire.currentWrite")];
  assert.deepEqual(JSON.parse(JSON.stringify(result.hits)), [{ key, title: query, website: "" }]);
});
test("bulk copy, rename across folders, remove one membership, unfollow everywhere", async () => {
  const { manage, folders } = sources();
  assert.equal(await manage("assign", { keys: [key, other], to: [target], from: null }), 1);
  assert.equal(folders[1].feeds.length, 2);
  assert.equal(await manage("rename", { key, title: "Changed" }), 1);
  assert.ok(folders.every((f) => f.feeds[0].title === "Changed"));
  assert.equal(await manage("assign", { keys: [key], to: [], from: origin }), 1);
  assert.equal(folders[0].feeds[0].id, other);
  assert.equal(folders[1].feeds.length, 2);
  assert.equal(await manage("unfollow", { keys: [key, other] }), 1);
  assert.ok(folders.every((f) => f.feeds.length === 0));
});
test("bulk move waits for the destination to contain every source", async () => {
  const { manage, folders, personalcollections, calls } = sources();
  const add = personalcollections.askAddFeeds;
  personalcollections.askAddFeeds = async () => {};
  const payload = { keys: [key, other], from: origin, to: [target] };
  assert.equal(await manage("assign", payload), 7);
  assert.equal(folders[0].feeds.length, 2);
  personalcollections.askAddFeeds = add;
  assert.equal(await manage("assign", payload), 1);
  assert.deepEqual(calls, ["copy", "remove"]);
  assert.equal(folders[0].feeds.length, 0);
});
test("stale, wrong account and foreign targets are rejected before removing originals", async () => {
  const { manage, folders, personalcollections, window, calls } = sources();
  assert.equal(await manage("assign", { keys: [key], from: origin, to: ["user/other/category/tech"] }), 5);
  assert.equal(await manage("renameFolder", { id: origin, label: "Tech" }), 8);
  personalcollections.askAddFeeds = async () => {
    window.streets.getUserId = () => "other";
  };
  assert.equal(await manage("assign", { keys: [key], from: origin, to: [target] }), 3);
  assert.equal(calls.length, 0);
  assert.equal(folders[0].feeds.length, 2);
});
test("folders, import with existing sources and idempotent repeated imports", async () => {
  const { manage, folders } = sources();
  assert.equal(await manage("create", { label: "New" }), 1);
  const id = folders.at(-1).id;
  assert.equal(await manage("renameFolder", { id, label: "Edited" }), 1);
  assert.equal(await manage("deleteFolder", { id }), 1);
  const groups = [
    { label: "News", feeds: [{ id: key, title: "Ignored" }] },
    { label: "Imported", feeds: [{ id: key, title: "Journal" }] },
  ];
  for (let i = 0; i < 2; i++) assert.equal(await manage("import", { groups }), 1);
  assert.equal(folders[0].feeds.length, 2);
  assert.equal(folders[0].feeds[0].title, "Journal");
  assert.equal(folders[2].feeds.length, 1);
});
test("preferences preserve unrelated favorites and stream read uses a server cutoff", async () => {
  const { manage, prefs, calls } = sources();
  prefs.favoritesOrderingId = JSON.stringify(["user/demo/tag/special", origin]);
  assert.equal(await manage("favorite", { id: key, enabled: true }), 1);
  assert.equal(await manage("reorder", { id: key, down: true, favorites: true }), 1);
  assert.deepEqual(JSON.parse(prefs.favoritesOrderingId), [origin, "user/demo/tag/special", key]);
  assert.equal(await manage("favorite", { id: key, enabled: false }), 1);
  assert.deepEqual(JSON.parse(prefs.favoritesOrderingId), [origin, "user/demo/tag/special"]);
  assert.equal(await manage("reorder", { id: origin, down: true, favorites: false }), 1);
  assert.deepEqual(JSON.parse(prefs.categoriesOrderingId), [target, origin]);
  assert.equal(await manage("alphabetize"), 1);
  assert.equal(prefs.categoriesOrderingId, "[]");
  assert.equal(await manage("readStream", { id: origin, days: 7, as_of: Date.now() - 604800000 }), 1);
  assert.ok(Math.abs(Date.now() - calls[0][1] - 604800000) < 3000);
});

test("empty folder preference is acknowledged by the server", async () => {
  const { manage, prefs, net } = sources();
  assert.equal(await manage("showEmpty", { enabled: true }), 1);
  assert.equal(prefs.emptyCategories, "show");
  net.POST = async () => ({});
  assert.equal(await manage("showEmpty", { enabled: false }), 6);
});

test("refresh only accepts an active feed or folder and encodes the ID", async () => {
  const { manage, net } = sources();
  const get = net.GET;
  let counter = 0;
  net.GET = async (path) => {
    if (path.startsWith(base + "streams/contents?")) {
      counter++;
      assert.equal(
        path,
        base + "streams/contents?streamId=" + encodeURIComponent(key) + "&count=100&unreadOnly=false",
      );
      return JSON.stringify({ id: key, items: [] });
    }
    return get(path);
  };
  assert.equal(await manage("loadStream", { id: "feed/unknown" }), 5);
  assert.equal(await manage("loadStream", { id: key }), 1);
  assert.equal(counter, 1);
  assert.equal(await manage("readStream", { id: key, days: 1, as_of: Date.now() }), 6);
});

test("initial sync requests only the verified feed page and checks the active user", async () => {
  const { manage, net, window } = sources();
  const paths = [];
  net.GET = async (path) => {
    paths.push(path);
    return { id: key, items: [] };
  };
  assert.equal(await manage("loadStream", { id: key, initial: true }), 1);
  assert.equal(await manage("loadStream", { id: origin, initial: true }), 5);
  window.streets.getUserId = () => "another";
  assert.equal(await manage("loadStream", { id: key, initial: true }), 3);
  assert.deepEqual(paths, [
    base + "streams/contents?streamId=" + encodeURIComponent(key) + "&count=100&unreadOnly=false",
  ]);
});

test("stream reads use the requested folder and do not replace an outstanding mark", async () => {
  const { window, net, run, manage } = sources();
  const get = net.GET;
  const post = net.POST;
  let complete;
  const pause = new Promise((resolve) => {
    complete = resolve;
  });
  net.POST = async (...args) => {
    await pause;
    return post(...args);
  };
  const pending = run(mark(false, true));
  await setImmediate();
  const write = window[Symbol.for("NetNewsWire.currentWrite")];
  assert.equal(write.result, 0);
  const requests = [];
  net.GET = async (path) => {
    if (!path.startsWith(base + "streams/contents?")) return get(path);
    requests.push(path);
    return { id: origin, items: [{ id: "one" }] };
  };
  assert.equal(await manage("loadStream", { id: origin, unread_only: true }), 1);
  assert.deepEqual(requests, [
    base + "streams/contents?streamId=" + encodeURIComponent(origin) + "&count=100&unreadOnly=true",
  ]);
  assert.equal(window[Symbol.for("NetNewsWire.currentWrite")], write);
  complete();
  await pending;
  await setImmediate();
  assert.equal(write.result, 1);
  assert.equal(await manage("loadStream", { id: key }), 6);
});

test("exact folder selection requires at least one confirmed destination before removal", async () => {
  const { manage, folders, personalcollections } = sources();
  const keys = [other, key],
    third = "user/demo/category/books";
  folders.push({ id: third, label: "Books", feeds: [] });
  assert.equal(await manage("organize", { keys, to: [] }), 7);
  const add = personalcollections.askAddFeeds;
  personalcollections.askAddFeeds = async (id, items) => (id === target ? add(id, items) : undefined);
  assert.equal(await manage("organize", { keys, to: [target, third] }), 7);
  assert.equal(folders[0].feeds.length, 2);
  personalcollections.askAddFeeds = add;
  assert.equal(await manage("organize", { keys, to: [target, third] }), 1);
  assert.deepEqual(
    folders.map((f) => f.feeds.length),
    [0, 2, 2],
  );
  assert.equal(await manage("refreshCatalog"), 1);
});

test("batch subscriptions resolve the folder once, chunk, verify and retry without duplicates", async () => {
  const { manage, folders, personalcollections, calls } = sources();
  const keys = Array.from({ length: 122 }, (_, i) => "feed/https://news.test/" + i);
  const add = personalcollections.askAddFeeds;
  let batches = 0;
  personalcollections.askAddFeeds = async (id, items) => {
    if (++batches === 2) throw Error("offline");
    await add(id, items);
  };
  assert.equal(await manage("subscribe", { label: "Weekend", keys }), 2);
  assert.equal(folders[2].feeds.length, 100);
  assert.equal(await manage("subscribe", { label: "Weekend", keys }), 1);
  assert.equal(await manage("subscribe", { label: "Weekend", keys }), 1);
  assert.deepEqual(
    folders[2].feeds.map((f) => f.id),
    keys,
  );
  assert.deepEqual(calls, ["create", "copy", "copy"]);
  folders.push({ ...folders[2] });
  assert.equal(await manage("subscribe", { label: "Weekend", keys }), 5);
});
test("related feeds are returned for native display", async () => {
  const { window, manage } = sources();
  assert.equal(await manage("similar", { key }), 1);
  assert.equal(window[Symbol.for("NetNewsWire.currentWrite")].hits[0].title, "Related");
});

test("personal advanced sources require a real destination and a read-back", async () => {
  const { manage, window, folders } = sources();
  const app = window.streets;
  const service = app.service;
  const emailAddress = "demo@example.test";
  const feedId = "feed/https://example.test/letter";
  const websiteId = "feed/https://example.test/rssbuilder";
  const aiId = "feed/https://example.test/ai";
  const services = {
    keywordalerts: { askSuggestFeed: async ({ keyword }) => ({ id: key, title: keyword }) },
    feeds: { askGenerateNewsletterEmail: async () => ({ emailAddress, feedId, other: "not visible" }) },
    websitefeeds: {
      askCreate: async (opts) => {
        assert.equal(opts.categoryId, target);
        folders[1].feeds.push({ id: websiteId });
        return websiteId;
      },
    },
    alerts: {
      askCreateAlert: async (opts) => {
        assert.equal(opts.source.items[0].id, origin);
        assert.equal(opts.categoryId, target);
        folders[1].feeds.push({ id: aiId });
        return { feedId: aiId };
      },
    },
  };
  app.service = (name) => services[name] || service(name);
  const data = () => window[Symbol.for("NetNewsWire.currentWrite")];
  assert.equal(await manage("keyword", { query: "journal" }), 1);
  assert.equal(data().hits[0].title, "journal");
  assert.equal(await manage("newsletter", { id: "user/another/category/other", title: "Wrong" }), 5);
  assert.equal(await manage("newsletter", { id: target, title: "Letter" }), 1);
  assert.equal(data().details.email, emailAddress);
  assert.equal(data().details.other, undefined);
  assert.equal(await manage("website", { id: target, url: "https://example.test", title: "RSS" }), 1);
  assert.equal(await manage("aiFeed", { id: target, scope: origin, query: "paper", title: "AI" }), 1);
  services.websitefeeds.askCreate = async () => "feed/missing";
  assert.equal(await manage("website", { id: target, url: "https://example.test", title: "RSS" }), 7);
});
test("personal mute filter writes check folder ownership and removal is scoped", async () => {
  const { manage, window } = sources();
  const app = window.streets;
  const service = app.service;
  let rules = [{ id: "different", term: { text: "demo" }, streamId: target }];
  const filters = {
    askListFilters: async () => rules,
    askSave: async (rule) => rules.push({ ...rule, id: "mine" }),
    askDelete: async (id) => {
      rules = rules.filter((r) => r.id !== id);
    },
  };
  app.service = (name) => (name === "personalmutefilters" ? filters : service(name));
  assert.equal(await manage("mutes", { id: origin, term: "hello" }), 1);
  assert.equal(await manage("mutes", { id: origin, remove: "different" }), 5);
  assert.equal(await manage("mutes", { id: origin, remove: "mine" }), 1);
  assert.equal(rules.length, 1);
});
test("team subscription changes require an editor and a server-listed folder", async () => {
  const { manage, window, net } = sources();
  const app = window.streets,
    service = app.service;
  const id = "enterprise/demo/category/team";
  const rows = [{ id, label: "Team", feeds: [] }];
  const get = net.GET;
  net.GET = async (p) => (p === base + "enterprise/collections?withStats=true" ? rows : get(p));
  app.service = (name) =>
    name === "enterprisecollections"
      ? {
          askAddFeed: async (_, item) => rows[0].feeds.push(item),
          askRemoveFeed: async () => rows[0].feeds.pop(),
        }
      : service(name);
  assert.equal(await manage("teams"), 9);
  app.hasBusinessAccess = () => true;
  assert.equal(await manage("teams"), 1);
  assert.equal(await manage("teamSource", { id, key, add: true }), 9);
  app.hasEditorBusinessAccess = () => true;
  assert.equal(await manage("teamSource", { id: origin, key, add: true }), 5);
  assert.equal(await manage("teamSource", { id, key, add: true }), 1);
  assert.equal(rows[0].feeds.length, 1);
  assert.equal(await manage("teamSource", { id, key, add: false }), 1);
  assert.equal(rows[0].feeds.length, 0);
});
