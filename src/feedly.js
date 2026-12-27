// Executed in the app's Feedly WebView2 document. Never export credentials.
async (request) => {
  if (location.origin !== "https://feedly.com" || window !== window.top)
    return { error: "origin" };
  async function call(path, body) {
    const response = await fetch("https://feedly.com/v3/" + path, {
      credentials: "same-origin", mode: "same-origin", redirect: "error",
      cache: "no-store", signal: AbortSignal.timeout(15000),
      headers: body ? { "Content-Type": "application/json" } : {},
      method: body ? "POST" : "GET",
      body: body ? JSON.stringify(body) : undefined
    });
    if (!response.ok) throw String(response.status);
    if (body && response.status === 204) return true;
    if (!response.headers.get("Content-Type")?.includes("json")) throw "format";
    const data = await response.json();
    if (data?.errorCode) throw "rejected";
    return data;
  }
  try {
    if (request.op === "profile") {
      const profile = await call("profile");
      if (!profile.id || typeof profile.id !== "string") throw "format";
      return { id: profile.id };
    }
    if (request.op === "folders") {
      const folders = await call("collections");
      if (!Array.isArray(folders)) throw "format";
      return { feeds: folders.flatMap(c => (c.feeds || []).map(f => ({
        key: f.id, name: f.title || f.id, folder: c.label || ""
      }))) };
    }
    if (request.op === "articles") {
      const params = new URLSearchParams({
        streamId: "user/" + request.user + "/category/global.all", count: "10",
        unreadOnly: "false"
      });
      if (request.next) params.set("continuation", request.next);
      const page = await call("streams/contents?" + params);
      if (!Array.isArray(page.items)) throw "format";
      return { next: page.continuation || "", items: page.items.map(a => ({
        feed: a.origin?.streamId || "", guid: a.id, title: a.title || "无标题",
        url: a.alternate?.[0]?.href || a.canonicalUrl || "", byline: a.author || "",
        date: Math.floor((a.published || a.crawled || 0) / 1000),
        body: (a.content?.content || a.summary?.content || "").slice(0, 24000),
        read: a.unread === false,
        star: (a.tags || []).some(t => t.id?.endsWith("/tag/global.saved"))
      })) };
    }
    if (request.op === "mark") {
      if ((await call("profile")).id !== request.user) throw "account";
      await call("markers", { action: request.action, type: "entries", entryIds: request.ids });
      return { ok: true };
    }
    return { error: "unsupported" };
  } catch (e) {
    return { error: typeof e === "string" ? e : "network" };
  }
}
