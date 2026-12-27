// Evaluated only in the official reader. No message handlers, credentials or
// arbitrary network requests. The host polls for a status or a bounded, typed result.
function write(job) {
  if (
    !["https://feedly.com", "https://www.feedly.com"].includes(location.origin) ||
    !location.pathname.startsWith("/i/") ||
    window !== window.top
  )
    return 4;
  const app = window.streets;
  if (!app?.getUserId || !app.service) return 4;
  const reading = job.change.kind === "manage" && job.change.action.op === "loadStream";
  const slot = Symbol.for(reading ? "NetNewsWire.currentStream" : "NetNewsWire.currentWrite");
  const current = { ticket: job.ticket, result: 0 };
  window[slot] = current;
  const until = Date.now() + (!reading && job.change.kind === "manage" ? 115000 : 25000);
  function check() {
    if (app !== window.streets || app.getUserId() !== job.user) throw 3;
    if (Date.now() > until || window[slot] !== current || !location.pathname.startsWith("/i/")) throw 6;
  }
  function decode(raw) {
    if (raw === "OK" || raw === "ok") return;
    const data = typeof raw === "string" && raw.trim() ? JSON.parse(raw) : raw;
    if (data === false || data?.success === false || data?.error || data?.errorCode) throw 2;
    return data;
  }
  async function loadStream(net, { id, unread_only }) {
    check();
    const result = decode(
      await net.GET(
        "!{cloud}/v3/streams/contents?streamId=" +
          encodeURIComponent(id) +
          "&count=100&unreadOnly=" +
          (unread_only === true),
      ),
    );
    check();
    return Array.isArray(result?.items) && (!result.id || result.id === id) ? 1 : 6;
  }

  async function organize(net, action) {
    const { op, id, key, keys, from, to } = action;
    if (op === "search" || op === "similar" || op === "keyword") {
      const feeds = app.service("feeds");
      let found;
      if (op === "keyword") {
        const alerts = app.service("keywordalerts");
        if (!alerts?.askSuggestFeed) return 4;
        found = [await alerts.askSuggestFeed({ keyword: action.query, languageCode: "zh" })];
      } else if (op === "similar") {
        if (!feeds?.askFeedRecommendations) return 4;
        found = (await feeds.askFeedRecommendations(key, 30)).recommendations;
      } else {
        if (!feeds?.askSearchFeeds) return 4;
        found = await feeds.askSearchFeeds(action.query, { fullTerm: true, numResults: 30 });
      }
      check();
      if (!Array.isArray(found)) return 6;
      current.hits = found
        .filter((f) => f?.id?.startsWith("feed/") && f.id.length <= 4096)
        .slice(0, 30)
        .map((f) => {
          let website = "";
          try {
            const url = new URL(f.website);
            if (
              ["http:", "https:"].includes(url.protocol) &&
              !url.username &&
              !url.password &&
              url.href.length <= 4096
            )
              website = url.href;
          } catch {}
          return { key: f.id, title: String(f.title || f.id.slice(5)).slice(0, 240), website };
        });
      return 1;
    }
    const mine = "user/" + job.user + "/category/";
    const owned = (value) => value?.startsWith(mine) && !value.slice(mine.length).startsWith("global.");
    const list = async () => {
      check();
      const data = decode(await net.GET("!{cloud}/v3/collections?withStats=true"));
      check();
      if (
        !Array.isArray(data) ||
        data.some((f) => !f.id?.startsWith("user/" + job.user + "/") || !Array.isArray(f.feeds))
      )
        throw 3;
      return data.filter((f) => owned(f.id));
    };
    const folders = await list();
    const byId = (target) => {
      const folder = folders.find((f) => f.id === target);
      if (!folder) throw 5;
      return folder;
    };
    const has = (folder, source) => folder.feeds.some((f) => f.id === source);
    const memberships = (source) => folders.filter((f) => has(f, source));
    const checkStream = () => {
      if (!folders.some((f) => f.id === id || has(f, id))) throw 5;
    };
    const personal = app.service("personalcollections");
    check();
    if (op === "teams" || op === "teamSource") {
      if (!app.hasBusinessAccess?.()) return 9;
      const team = app.service("enterprisecollections");
      const teamList = async () => {
        const rows = decode(await net.GET("!{cloud}/v3/enterprise/collections?withStats=true"));
        check();
        if (!Array.isArray(rows) || rows.some((g) => !g.id || !Array.isArray(g.feeds))) throw 6;
        return rows;
      };
      let rows = await teamList();
      if (op === "teamSource") {
        if (!app.hasEditorBusinessAccess?.()) return 9;
        const target = rows.find((g) => g.id === id);
        if (!target || owned(id)) return 5;
        if (action.add !== has(target, key)) {
          if (action.add) await team.askAddFeed(id, { id: key });
          else await team.askRemoveFeed(id, key);
          check();
          rows = await teamList();
          if (!rows.some((g) => g.id === id && has(g, key) === action.add)) return 7;
        }
      }
      current.details = {
        kind: "teams",
        groups: rows.map((g) => ({
          id: g.id,
          label: g.label || g.id,
          feeds: g.feeds
            .filter((f) => f.id?.startsWith("feed/"))
            .map((f) => [f.id, String(f.title || f.id.slice(5))]),
        })),
      };
      return 1;
    }
    if (op === "mutes") {
      byId(id);
      const filters = app.service("personalmutefilters");
      if (!filters?.askListFilters) return 4;
      const read = async () => {
        const rules = await filters.askListFilters({ forceRefresh: true });
        check();
        if (!Array.isArray(rules)) throw 6;
        return rules.filter((rule) => rule.streamId === id && typeof rule.id === "string" && rule.term?.text);
      };
      let rules = await read();
      if (action.term && !rules.some((rule) => rule.term.text === action.term)) {
        await filters.askSave({ streamId: id, term: { text: action.term }, active: true });
        check();
        rules = await read();
        if (!rules.some((rule) => rule.term.text === action.term)) return 6;
      }
      if (action.remove) {
        if (!rules.some((rule) => rule.id === action.remove)) return 5;
        await filters.askDelete(action.remove);
        check();
        rules = await read();
        if (rules.some((rule) => rule.id === action.remove)) return 6;
      }
      current.details = { kind: "mutes", id, items: rules.map((rule) => [rule.id, rule.term.text]) };
      return 1;
    }
    if (op === "refreshCatalog") {
      const preferences = decode(await net.GET("!{cloud}/v3/preferences"));
      check();
      return preferences && typeof preferences === "object" ? 1 : 6;
    }
    if (op === "loadStream") {
      checkStream();
      return loadStream(net, action);
    }
    if (op === "showEmpty") {
      const value = action.enabled ? "show" : "hide";
      decode(await net.POST("!{cloud}/v3/preferences", { emptyCategories: value }));
      check();
      const saved = decode(await net.GET("!{cloud}/v3/preferences"));
      check();
      return saved?.emptyCategories === value ? 1 : 6;
    }
    if (op === "readStream") {
      checkStream();
      const reader = app.service("reader");
      if (!reader?.askMarkStreamAsRead) return 4;
      if (
        !Number.isSafeInteger(action.as_of) ||
        action.as_of <= 0 ||
        Math.abs(Date.now() - action.days * 86400000 - action.as_of) > 120000
      )
        return 6;
      decode(await reader.askMarkStreamAsRead(id, { asOf: action.as_of, silently: true }));
      check();
      return 1;
    }
    if (["favorite", "reorder", "alphabetize"].includes(op)) {
      const favorites = op === "favorite" || action.favorites;
      const pref = favorites ? "favoritesOrderingId" : "categoriesOrderingId";
      const prefs = async () => {
        const data = decode(await net.GET("!{cloud}/v3/preferences"));
        check();
        const raw = data?.[pref] ?? [];
        const order = typeof raw === "string" ? JSON.parse(raw) : raw;
        if (!Array.isArray(order) || order.some((s) => typeof s !== "string")) throw 6;
        return order;
      };
      let order = await prefs();
      if (op === "favorite") {
        checkStream();
        order = order.filter((s) => s !== id);
        if (action.enabled) order.unshift(id);
      } else if (op === "alphabetize") order = [];
      else {
        checkStream();
        if (!favorites) {
          const sorted = folders
            .slice()
            // Follow the same default order as the native sidebar, independent of browser locale.
            .sort((a, b) => {
              const left = (a.label?.trim() ? a.label : "未命名文件夹").toLowerCase();
              const right = (b.label?.trim() ? b.label : "未命名文件夹").toLowerCase();
              return left < right ? -1 : left > right ? 1 : 0;
            })
            .map((f) => f.id);
          order = [...new Set([...order.filter((s) => sorted.includes(s)), ...sorted])];
        }
        const at = order.indexOf(id),
          step = action.down ? 1 : -1;
        let next = at + step;
        // Boards and other favorites outside the source manager keep their slots.
        while (
          favorites &&
          next >= 0 &&
          next < order.length &&
          !folders.some((f) => f.id === order[next] || has(f, order[next]))
        )
          next += step;
        if (at < 0 || next < 0 || next >= order.length) return 5;
        [order[at], order[next]] = [order[next], order[at]];
      }
      check();
      decode(await net.POST("!{cloud}/v3/preferences", { [pref]: JSON.stringify(order) }));
      check();
      return JSON.stringify(await prefs()) === JSON.stringify(order) ? 1 : 6;
    }
    if (!personal) return 4;
    const chunks = async (items, apply) => {
      for (let offset = 0; offset < items.length; offset += 100) {
        check();
        await apply(items.slice(offset, offset + 100));
        check();
      }
    };
    const addTo = async (folder, entries) => {
      if (!owned(folder.id)) throw 5;
      const fresh = entries.filter((f) => !has(folder, f.id));
      await chunks(fresh, (part) => personal.askAddFeeds(folder.id, part));
    };
    const removeFrom = async (folder, ids) => {
      if (!owned(folder.id)) throw 5;
      await chunks(
        ids.filter((k) => has(folder, k)),
        (part) => personal.askRemoveFeeds(folder.id, part),
      );
    };
    const ensureIn = (groups, target, ids) =>
      groups.some((g) => g.id === target && ids.every((k) => has(g, k)));
    let verify;
    switch (op) {
      case "newsletter":
      case "website":
      case "aiFeed": {
        const group = byId(id);
        let source;
        if (op === "newsletter") {
          const feeds = app.service("feeds");
          if (!feeds?.askGenerateNewsletterEmail) return 4;
          const result = await feeds.askGenerateNewsletterEmail();
          check();
          source = result?.feedId;
          if (!source?.startsWith("feed/") || !result.emailAddress?.includes("@")) return 6;
          await addTo(group, [{ id: source, title: action.title }]);
          current.details = { kind: "newsletter", email: result.emailAddress };
        } else if (op === "website") {
          const builder = app.service("websitefeeds");
          if (!builder?.askCreate) return 4;
          source = await builder.askCreate({
            categoryId: id,
            title: action.title,
            url: action.url,
            cssSelector: action.selector || undefined,
          });
        } else {
          byId(action.scope);
          const alerts = app.service("alerts");
          if (!alerts?.askCreateAlert) return 4;
          const result = await alerts.askCreateAlert({
            categoryId: id,
            title: action.title,
            layers: [{ type: "matches", salience: "mention", parts: [{ text: action.query }] }],
            source: { items: [{ id: action.scope, type: "stream" }] },
          });
          source = result?.feedId;
        }
        check();
        if (!source?.startsWith("feed/")) return 6;
        verify = (rows) => ensureIn(rows, id, [source]);
        break;
      }
      case "create":
      case "renameFolder": {
        const label = action.label.trim();
        if (folders.some((f) => f.label === label && f.id !== id)) return 8;
        if (id) byId(id);
        const saved = await personal.askSave(id ? { id, label } : { label });
        const expected = id || saved?.id;
        verify = (rows) => rows.some((f) => f.id === expected && f.label === label);
        break;
      }
      case "deleteFolder":
        byId(id);
        await personal.askDeleteCollection(id);
        verify = (rows) => !rows.some((f) => f.id === id);
        break;
      case "rename": {
        const existing = memberships(key);
        if (!existing.length) return 5;
        for (const folder of existing) {
          check();
          await personal.askRenameFeed(folder.id, { id: key, title: action.title });
        }
        verify = (rows) =>
          existing.every((g) =>
            rows.some((f) => f.id === g.id && f.feeds.some((s) => s.id === key && s.title === action.title)),
          );
        break;
      }
      case "organize":
      case "assign": {
        const replace = op === "organize";
        if (replace && (!to.length || keys.some((k) => !memberships(k).length))) return 7;
        const targets = to.map(byId);
        const old = from ? byId(from) : null;
        if (old && keys.some((k) => !has(old, k))) return 7;
        if (!old && keys.some((k) => !memberships(k).length && !k.startsWith("feed/"))) return 5;
        const items = keys.map((k) => {
          const title = memberships(k)[0]?.feeds.find((s) => s.id === k)?.title;
          return title ? { id: k, title } : { id: k };
        });
        for (const folder of targets) await addTo(folder, items);
        // Keep all originals until every destination is confirmed.
        if ((old || replace) && to.length) {
          const copied = await list();
          if (!to.every((target) => ensureIn(copied, target, keys))) return 7;
        }
        if (replace) {
          for (const folder of folders) if (!to.includes(folder.id)) await removeFrom(folder, keys);
          verify = (rows) =>
            to.every((t) => ensureIn(rows, t, keys)) &&
            !rows.some((g) => !to.includes(g.id) && keys.some((k) => has(g, k)));
          break;
        }
        if (old) await removeFrom(old, keys);
        verify = (rows) =>
          to.every((t) => ensureIn(rows, t, keys)) &&
          (!from || !rows.some((g) => g.id === from && keys.some((k) => has(g, k))));
        break;
      }
      case "unfollow":
        if (keys.some((k) => !memberships(k).length)) return 7;
        for (const folder of folders) await removeFrom(folder, keys);
        verify = (rows) => !rows.some((g) => keys.some((k) => has(g, k)));
        break;
      case "subscribe":
      case "import": {
        const expected = [];
        const groups =
          op === "subscribe" ? [{ label: action.label, feeds: keys.map((id) => ({ id })) }] : action.groups;
        for (const group of groups) {
          check();
          const matches = folders.filter((f) => f.label === group.label);
          if (matches.length > 1) return 5;
          const folder = matches[0] || (await personal.askSave({ label: group.label }));
          check();
          await addTo({ id: folder.id, feeds: folder.feeds || [] }, group.feeds);
          expected.push([folder.id, group.feeds.map((f) => f.id)]);
        }
        verify = (rows) => expected.every(([target, ids]) => ensureIn(rows, target, ids));
        break;
      }
      default:
        return 4;
    }
    for (const delay of [0, 900, 2000]) {
      if (delay) await new Promise((resolve) => setTimeout(resolve, delay));
      if (verify(await list())) return 1;
    }
    return 7;
  }

  async function perform() {
    check();
    const net = app.service("net");
    if (!net?.GET) return 4;
    // Background jobs already belong to the verified personal catalog. Avoid
    // fetching profile and the entire catalog again for every newly added feed.
    if (reading && job.change.action.initial === true) {
      if (!job.change.action.id?.startsWith("feed/")) return 5;
      return loadStream(net, job.change.action);
    }
    if (!net.POST) return 4;
    const profile = decode(await net.GET("!{cloud}/v3/profile"));
    if (profile?.id !== job.user) return 3;
    check();
    const change = job.change;
    if (change.kind === "manage") return organize(net, change.action);
    if (change.kind === "mark") {
      const { ids, star, value } = change;
      const saved = "user/" + job.user + "/tag/global.saved";
      if (star) {
        const tag = "!{cloud}/v3/tags/" + encodeURIComponent(saved);
        if (value) decode(await net.PUT(tag, { entryIds: ids }));
        else decode(await net.DEL(tag + "/" + encodeURIComponent(ids.join(","))));
      } else {
        decode(
          await net.POST("!{cloud}/v3/markers", {
            action: value ? "markAsRead" : "keepUnread",
            type: "entries",
            entryIds: ids,
          }),
        );
      }
      // Allow for propagation delay. Retry only the read, never the mutation.
      for (const delay of [0, 1000, 2200]) {
        if (delay) await new Promise((resolve) => setTimeout(resolve, delay));
        check();
        const entries = decode(await net.POST("!{cloud}/v3/entries/.mget", ids));
        check();
        if (
          Array.isArray(entries) &&
          ids.every((id) => {
            const entry = entries.find((e) => e.id === id);
            if (!entry) return false;
            if (!star) return entry.unread === !value;
            return (entry.tags ?? []).some((t) => t.id === saved) === value;
          })
        )
          return 1;
      }
      return 6;
    } else if (change.kind === "subscription") {
      const { add, folder, key } = change;
      const collections = app.service("personalcollections");
      if (!collections?.askAddFeed || !collections.askRemoveFeed) return 4;
      const list = async () => {
        const data = decode(await net.GET("!{cloud}/v3/collections"));
        check();
        if (!Array.isArray(data)) throw 6;
        return data;
      };
      const mine = "user/" + job.user + "/category/";
      const matches = (await list()).filter((f) => f.label === folder);
      if (matches.length > 1) return 5;
      let target = matches[0];
      check();
      if (!target && add) {
        target = await collections.askSave({ label: folder });
        check();
      }
      if (!target?.id?.startsWith(mine)) return 5;
      const has = (f) => f.feeds.some((feed) => feed.id === key);
      if (add && (!target.feeds || !has(target))) await collections.askAddFeed(target.id, { id: key });
      if (!add && has(target)) await collections.askRemoveFeed(target.id, key);
      check();
      const result = (await list()).find((f) => f.id === target.id);
      if (!result || has(result) !== add) return 6;
    } else return 4;
    check();
    return 1;
  }
  perform().then(
    (code) => {
      current.result = code;
    },
    (error) => {
      current.result = [2, 3, 5, 6, 7, 8, 9].includes(error) ? error : 2;
    },
  );
  return 0;
}
