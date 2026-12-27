// Evaluated only in the official reader. No message handlers, credentials or
// caller-supplied URLs. The host polls only the numeric result of this job.
function write(job) {
  if (
    !["https://feedly.com", "https://www.feedly.com"].includes(location.origin) ||
    !location.pathname.startsWith("/i/") ||
    window !== window.top
  )
    return 4;
  const app = window.streets;
  if (!app?.getUserId || !app.service) return 4;
  const slot = Symbol.for("NetNewsWire.currentWrite");
  const current = { ticket: job.ticket, result: 0 };
  window[slot] = current;
  const until = Date.now() + 25000;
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
  async function perform() {
    check();
    const net = app.service("net");
    if (!net?.GET || !net.POST) return 4;
    const profile = decode(await net.GET("!{cloud}/v3/profile"));
    if (profile?.id !== job.user) return 3;
    check();
    const change = job.change;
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
      current.result = [2, 3, 5, 6].includes(error) ? error : 2;
    },
  );
  return 0;
}
