import { computed, Image, Scroll, Text, View } from "nsh";
import { feeds, logo, send, state, type Filter } from "./store";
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
        paddingLeft: p.child ? 21 : 11,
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
    <View style={{ marginTop: 18 }}>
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
                  : state().restoring
                    ? "正在恢复登录…"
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
        <Account remote={false} />
        <Account remote={true} />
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
