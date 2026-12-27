import { computed, Image, Scroll, signal, Text, View } from "nsh";
import { feeds, logo, send, state, type Filter, type Management } from "./store";
import { bar, focus, font, lift, line, tone } from "./theme";
import { Glyph, SourceMark, Tool } from "./Controls";

function Nav(p: {
  title: string;
  filter: Filter;
  icon: string;
  count?: number;
  child?: boolean;
  error?: boolean;
}) {
  const source = () => typeof p.filter === "object" && "Feed" in p.filter;
  const section = () => typeof p.filter === "object" && "Account" in p.filter;
  const chosen = () => JSON.stringify(p.filter) === JSON.stringify(state().filter);
  return (
    <View
      role="button"
      accessibilityLabel={p.title}
      accessibilityState={{ selected: chosen() }}
      onPress={() => send("filter", p.filter)}
      focusVisibleStyle={focus()}
      hoverStyle={{ backgroundColor: tone().hover }}
      activeStyle={{ backgroundColor: tone().pressed }}
      style={{
        ...line,
        height: p.filter === "All" ? 50 : 38,
        paddingLeft: p.child ? 44 : 11,
        paddingRight: 12,
        gap: 10,
        borderRadius: 8,
        ...(chosen() ? lift(4) : {}),
        cursor: "pointer",
        backgroundColor: chosen() ? tone().select : tone().rail,
      }}
    >
      <If when={source() && !p.error}>
        <SourceMark name={p.title} size={22} />
      </If>
      <If when={!source() || !!p.error}>
        <Glyph code={p.icon} active={chosen() || p.filter === "All"} size={p.filter === "All" ? 19 : 16} />
      </If>
      <Text
        style={{
          flex: 1,
          color: p.error ? tone().error : tone().body,
          numberOfLines: 1,
          fontSize: section() || p.filter === "All" ? 16 : 14,
          fontWeight: chosen() || section() ? "700" : "500",
        }}
      >
        {p.title}
      </Text>
      <If when={(p.count ?? 0) > 0}>
        <Text
          style={{ fontFamily: font.figures, fontSize: 13, color: chosen() ? tone().accent : tone().muted }}
        >
          {p.count}
        </Text>
      </If>
    </View>
  );
}

function Account(p: { remote: boolean; manage: (target: Management) => void }) {
  const options = signal(false);
  const groups = computed(() => {
    if (p.remote && state().catalog.groups.length) {
      const byKey = new Map(
        feeds()
          .filter((f) => f.remote)
          .map((f) => [f.key, f]),
      );
      return state().catalog.groups.map((g) => {
        const items = g.keys
          .flatMap((k) => (byKey.get(k) ? [byKey.get(k)!] : []))
          .sort((a, b) => a.name.localeCompare(b.name));
        return {
          name: g.name,
          id: g.id,
          items,
          collapsed: g.collapsed,
          unread: items.reduce((n, s) => n + s.unread, 0),
        };
      });
    }
    const byFolder = new Map<string, ReturnType<typeof feeds>>();
    for (const feed of feeds()) {
      if (feed.remote !== p.remote) continue;
      if (!byFolder.has(feed.folder)) byFolder.set(feed.folder, []);
      byFolder.get(feed.folder)!.push(feed);
    }
    return Array.from(byFolder, ([name, items]) => ({
      name,
      id: "",
      items,
      collapsed: !!name && items[0].collapsed,
      unread: items.reduce((n, s) => n + s.unread, 0),
    }));
  });
  const pinned = computed(() => {
    const items: { title: string; filter: Filter; count: number }[] = [];
    if (p.remote)
      for (const id of state().catalog.favorites) {
        const feed = feeds().find((f) => f.remote && f.key === id);
        const folder = groups().find((g) => g.id === id);
        if (feed) items.push({ title: feed.name, filter: { Feed: id }, count: feed.unread });
        else if (folder) items.push({ title: folder.name, filter: { Collection: id }, count: folder.unread });
      }
    return items;
  });
  return (
    <View style={{ marginTop: 18 }}>
      <View style={line}>
        <View style={{ flex: 1 }}>
          <Nav
            filter={{ Account: p.remote }}
            icon={p.remote ? "\uE753" : "\uE7F8"}
            title={p.remote ? "Feedly" : "本地订阅"}
          />
        </View>
        <If when={p.remote && (state().web || state().connected || state().cached)}>
          <Tool
            label="Feedly 选项"
            icon={"\uE712"}
            compact
            selected={options()}
            press={() => options.update((v) => !v)}
          />
        </If>
      </View>
      <If when={p.remote}>
        <View style={{ paddingHorizontal: 6, marginBottom: 4, gap: 2 }}>
          <If when={state().web && !state().webReady && !state().restoring}>
            <Tool label="重新登录" outline press={() => send("web")} disabled={state().busy} />
          </If>
          <If when={!state().web && !state().connected}>
            <View style={{ ...line, gap: 4 }}>
              <Tool
                label="登录 Feedly"
                outline
                compact
                grow
                press={() => send("web")}
                disabled={state().busy}
              />
              <Tool label="API 登录" compact press={() => send("api")} disabled={state().busy} />
            </View>
          </If>
          <If when={options()}>
            <If when={state().webReady}>
              <Tool
                label="管理订阅源"
                selected
                press={() => {
                  options.set(false);
                  p.manage({});
                }}
              />
              <Tool
                label="发现订阅源"
                press={() => {
                  options.set(false);
                  p.manage({ page: "discover" });
                }}
              />
            </If>
            <If when={state().webReady || state().connected}>
              <Tool
                label="添加 Feedly 订阅"
                press={() => {
                  options.set(false);
                  send("begin", true);
                }}
                disabled={state().busy || !!state().write}
              />
              <Tool label="同步 Feedly" press={() => send("sync")} disabled={state().busy || !!state().write} />
              <If when={state().legacy}>
                <Tool
                  label="同步旧标记"
                  press={() => send("importMarks")}
                  disabled={state().busy || !!state().write}
                />
              </If>
            </If>
            <If when={state().web}>
              <Tool label="打开网页" press={() => send("web")} disabled={state().busy} />
            </If>
            <If when={state().web || state().connected}>
              <Tool
                label="断开"
                press={() => {
                  options.set(false);
                  send("disconnect");
                }}
                disabled={state().busy}
              />
            </If>
            <If when={state().cached}>
              <Tool label="清除 Feedly 缓存" press={() => send("forget")} disabled={state().busy} />
            </If>
          </If>
        </View>
      </If>
      <If when={!!pinned().length}>
        <View style={{ ...line, gap: 7, paddingLeft: 10, height: 28 }}>
          <Glyph code="\uE734" size={13} />
          <Text style={{ color: tone().muted, fontSize: 12 }}>收藏</Text>
        </View>
        <Each of={pinned()}>
          {(item) => <Nav filter={item().filter} title={item().title} count={item().count} icon="\uE8B7" />}
        </Each>
        <View style={{ height: 1, marginVertical: 6, backgroundColor: tone().rule }} />
      </If>
      <Each of={groups().filter((g) => !g.id || state().catalog.show_empty || g.items.length > 0)}>
        {(group) => (
          <View>
            <If when={!!group().name}>
              <View style={line}>
                <View
                  role="button"
                  accessibilityLabel={(group().collapsed ? "展开" : "收起") + group().name}
                  accessibilityState={{ expanded: !group().collapsed }}
                  onPress={() => send("toggleFolder", [p.remote, group().id || group().name])}
                  style={{
                    width: 26,
                    height: 32,
                    alignItems: "center",
                    justifyContent: "center",
                    cursor: "pointer",
                    borderRadius: 6,
                  }}
                  focusVisibleStyle={focus()}
                  hoverStyle={{ backgroundColor: tone().hover }}
                >
                  <Glyph code={group().collapsed ? "\uE76C" : "\uE70D"} size={12} />
                </View>
                <View style={{ flex: 1 }}>
                  <Nav
                    title={group().name}
                    filter={group().id ? { Collection: group().id } : { Folder: [p.remote, group().name] }}
                    icon={"\uE8B7"}
                    count={group().unread}
                  />
                </View>
              </View>
            </If>
            <Each of={group().collapsed ? [] : group().items}>
              {(feed) => (
                <Nav
                  child={!!group().name}
                  filter={{ Feed: feed().key }}
                  title={feed().name}
                  count={feed().unread}
                  error={!!feed().error}
                  icon={feed().error ? "\uE7BA" : "\uE8A1"}
                />
              )}
            </Each>
          </View>
        )}
      </Each>
    </View>
  );
}

export function Sidebar(p: { manage: (target: Management) => void }) {
  const unread = computed(() => feeds().reduce((n, f) => n + f.unread, 0));
  return (
    <View testID="sidebar" style={{ flex: 1, backgroundColor: tone().rail }}>
      <View style={{ ...bar(12), gap: 7 }}>
        <Image src={logo} style={{ width: 22, height: 22 }} />
        <Text
          style={{
            color: tone().ink,
            flex: 1,
            numberOfLines: 1,
            fontFamily: font.ui,
            fontWeight: "700",
            fontSize: 15,
            letterSpacing: -0.4,
          }}
        >
          NetNewsWire
        </Text>
        <Tool
          label="＋ 添加订阅"
          hint="添加本地订阅"
          compact
          icon={"\uE710"}
          press={() => send("begin", false)}
        />
      </View>
      <Scroll style={{ flex: 1 }} contentStyle={{ paddingHorizontal: 10, paddingBottom: 18, paddingTop: 8 }}>
        <Nav filter="All" title="全部文章" icon={"\uE945"} />
        <Nav filter="Today" title="今天" icon={"\uE787"} />
        <Nav filter="Unread" title="未读" icon={"\uE8C3"} count={unread()} />
        <Nav filter="Starred" title="星标" icon={"\uE734"} />
        <Account remote={false} manage={p.manage} />
        <Account remote={true} manage={p.manage} />
      </Scroll>
      <View
        style={{
          ...line,
          justifyContent: "space-between",
          height: 44,
          paddingHorizontal: 8,
        }}
      >
        <Tool label="导入 OPML" compact press={() => send("opml", true)} disabled={state().busy} />
        <Tool label="导出" compact press={() => send("opml", false)} disabled={state().busy} />
      </View>
    </View>
  );
}
