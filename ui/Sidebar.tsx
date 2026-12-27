import { computed, Image, Scroll, Text, View } from "nsh";
import { feeds, logo, send, state, type Filter } from "./store";
import { bar, focus, font, line, tone } from "./theme";
import { Glyph, Tool } from "./Controls";

function Nav(p: {
  title: string;
  filter: Filter;
  icon: string;
  count?: number;
  child?: boolean;
  error?: boolean;
}) {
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
        height: p.child ? 34 : 38,
        paddingLeft: p.child ? 28 : 11,
        paddingRight: 12,
        gap: 10,
        borderLeftWidth: 2,
        cursor: "pointer",
        borderLeftColor: chosen() ? tone().accent : tone().rail,
        backgroundColor: chosen() ? tone().select : tone().rail,
      }}
    >
      <Glyph code={p.icon} active={chosen()} size={p.child ? 14 : 16} />
      <Text
        style={{
          flex: 1,
          color: p.error ? tone().error : chosen() ? tone().accent : tone().ink,
          numberOfLines: 1,
          fontSize: p.child ? 13 : 14,
          fontWeight: chosen() ? "600" : "400",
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

function Account(p: { remote: boolean }) {
  const groups = computed(() => {
    const byFolder = new Map<string, ReturnType<typeof feeds>>();
    for (const feed of feeds()) {
      if (feed.remote !== p.remote) continue;
      if (!byFolder.has(feed.folder)) byFolder.set(feed.folder, []);
      byFolder.get(feed.folder)!.push(feed);
    }
    return Array.from(byFolder, ([name, items]) => ({
      name,
      items,
      unread: items.reduce((n, s) => n + s.unread, 0),
    }));
  });
  return (
    <View style={{ marginTop: 14, borderTopWidth: 1, borderColor: tone().edge, paddingTop: 6 }}>
      <Nav
        filter={{ Account: p.remote }}
        icon={p.remote ? "\uE753" : "\uE7F8"}
        title={p.remote ? "Feedly" : "本地订阅"}
      />
      <If when={p.remote}>
        <View style={{ paddingHorizontal: 6, marginBottom: 4 }}>
          <If when={state().web || state().connected}>
            <Text
              style={{
                fontSize: 12,
                color: tone().muted,
                paddingLeft: 7,
                paddingVertical: 4,
                numberOfLines: 2,
              }}
            >
              {state().web
                ? state().webReady
                  ? "网页阅读 · 标记仅本机"
                  : "网页需要登录"
                : state().renewable
                  ? "已连接 · 自动续期"
                  : "已连接 · 到期需重新授权"}
            </Text>
            <View style={{ ...line, justifyContent: "space-between" }}>
              <Tool
                label={state().web ? "打开网页" : "同步 Feedly"}
                compact
                press={() => (state().web ? send("web") : send("sync"))}
                disabled={state().busy}
              />
              <Tool label="断开" compact press={() => send("disconnect")} />
            </View>
            <If when={state().connected}>
              <Tool
                label="添加 Feedly 订阅"
                outline
                press={() => send("begin", true)}
                disabled={state().busy}
              />
            </If>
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
        </View>
      </If>
      <Each of={groups()}>
        {(group) => (
          <View>
            <If when={!!group().name}>
              <Nav
                title={group().name}
                filter={{ Folder: [p.remote, group().name] }}
                icon={"\uE8B7"}
                count={group().unread}
              />
            </If>
            <Each of={group().items}>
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
      <If when={p.remote && state().cached}>
        <View style={{ alignItems: "flex-start", marginTop: 6 }}>
          <Tool label="清除 Feedly 缓存" press={() => send("forget")} disabled={state().busy} />
        </View>
      </If>
    </View>
  );
}

export function Sidebar() {
  const unread = computed(() => feeds().reduce((n, f) => n + f.unread, 0));
  return (
    <View testID="sidebar" style={{ flex: 1, backgroundColor: tone().rail }}>
      <View style={{ ...bar(12), borderColor: tone().edge, gap: 10 }}>
        <Image src={logo} style={{ width: 28, height: 28 }} />
        <Text
          style={{
            color: tone().ink,
            flex: 1,
            numberOfLines: 1,
            fontFamily: font.ui,
            fontWeight: "700",
            fontSize: 17,
            letterSpacing: -0.4,
          }}
        >
          NetNewsWire
        </Text>
      </View>
      <View style={{ ...line, paddingHorizontal: 12, paddingVertical: 14, gap: 6 }}>
        <Tool label="＋ 添加订阅" primary grow press={() => send("begin", false)} />
        <Tool label="刷新" compact disabled={state().busy} press={() => send("refresh")} />
      </View>
      <Scroll style={{ flex: 1 }} contentStyle={{ paddingHorizontal: 8, paddingBottom: 18 }}>
        <Nav filter="All" title="全部文章" icon={"\uE8A5"} />
        <Nav filter="Today" title="今天" icon={"\uE787"} />
        <Nav filter="Unread" title="未读" icon={"\uE8C3"} count={unread()} />
        <Nav filter="Starred" title="星标" icon={"\uE734"} />
        <Account remote={false} />
        <Account remote={true} />
      </Scroll>
      <View
        style={{
          ...line,
          justifyContent: "space-between",
          height: 52,
          paddingHorizontal: 8,
          borderTopWidth: 1,
          borderColor: tone().edge,
        }}
      >
        <Tool label="导入 OPML" compact press={() => send("opml", true)} disabled={state().busy} />
        <Tool label="导出" compact press={() => send("opml", false)} disabled={state().busy} />
      </View>
    </View>
  );
}
