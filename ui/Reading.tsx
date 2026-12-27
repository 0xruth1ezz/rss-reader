import { computed, effect, keymap, List, type ListRef, Scroll, type ScrollRef, signal, Text, View } from "nsh";
import { TextView } from "nsh/base";
import { article, feeds, rows, send, state, type Management, type ReadScope, type Summary } from "./store";
import { bar, focus, font, lift, line, tone } from "./theme";
import { Field, SourceMark, Tool } from "./Controls";

function currentFeed() {
  const f = state().filter;
  if (typeof f === "object" && "Feed" in f) return feeds().find((s) => s.key === f.Feed);
}
function heading() {
  const f = state().filter;
  if (typeof f === "string") return { All: "全部文章", Today: "今天", Unread: "未读", Starred: "星标" }[f];
  if ("Account" in f) return f.Account ? "Feedly" : "本地订阅";
  if ("Folder" in f) return f.Folder[1];
  if ("Collection" in f) return state().catalog.groups.find((g) => g.id === f.Collection)?.name ?? "Feedly";
  return currentFeed()?.name ?? "文章";
}
function Story(p: { item: Summary }) {
  const current = () => article()?.id === p.item.id;
  return (
    <View style={{ paddingHorizontal: 10, paddingVertical: 3 }}>
      <View
        role="button"
        accessibilityLabel={p.item.title}
        accessibilityState={{ selected: current() }}
        onPress={() => send("select", p.item.id)}
        focusVisibleStyle={focus()}
        hoverStyle={{ backgroundColor: tone().hover }}
        activeStyle={{ backgroundColor: tone().pressed }}
        style={{
          flexDirection: "row",
          gap: 10,
          padding: 12,
          cursor: "pointer",
          borderRadius: 9,
          ...(current() ? { ...lift(7), backgroundColor: tone().select } : {}),
        }}
      >
        <SourceMark name={p.item.source} />
        <View style={{ flex: 1, gap: 6 }}>
          <View style={{ ...line, gap: 6 }}>
            <Text style={{ flex: 1, fontSize: 13, fontWeight: "600", color: tone().body, numberOfLines: 1 }}>
              {p.item.source}
            </Text>
            <If when={p.item.star}>
              <Text style={{ fontSize: 14, color: tone().accent }}>★</Text>
            </If>
            <If when={!p.item.read}>
              <View style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: tone().signal }} />
            </If>
            <Text
              style={{
                fontSize: 12,
                fontFamily: font.figures,
                color: tone().muted,
                width: 39,
                textAlign: "right",
              }}
            >
              {p.item.date}
            </Text>
          </View>
          <Text
            style={{
              fontSize: 15,
              lineHeight: 21,
              fontWeight: !p.item.read || current() ? "700" : "500",
              numberOfLines: 3,
              color: tone().ink,
            }}
          >
            {p.item.title}
          </Text>
          <If when={!!p.item.body}>
            <Text style={{ fontSize: 14, lineHeight: 21, numberOfLines: 3, color: tone().muted }}>
              {p.item.body}
            </Text>
          </If>
        </View>
      </View>
      <View
        style={{
          height: 1,
          marginTop: 4,
          marginLeft: 54,
          marginRight: 12,
          backgroundColor: current() ? undefined : tone().rule,
        }}
      />
    </View>
  );
}

function ScopePicker() {
  const choices: [ReadScope, string][] = [
    ["All", "全部"],
    ["Unread", "仅未读"],
    ["Read", "已读"],
  ];
  return (
    <View style={{ ...line, padding: 3, gap: 2, backgroundColor: tone().pressed, borderRadius: 9 }}>
      <Each of={choices}>
        {(choice) => (
          <View
            role="button"
            accessibilityLabel={choice()[1]}
            accessibilityState={{ selected: state().scope === choice()[0] }}
            onPress={() => send("scope", choice()[0])}
            focusVisibleStyle={focus()}
            hoverStyle={{ backgroundColor: tone().hover }}
            style={{
              flex: 1,
              height: 27,
              borderRadius: 6,
              cursor: "pointer",
              alignItems: "center",
              justifyContent: "center",
              ...(state().scope === choice()[0] ? { backgroundColor: tone().segment, ...lift(3) } : {}),
            }}
          >
            <Text
              style={{
                fontSize: 13,
                fontWeight: state().scope === choice()[0] ? "600" : "400",
                color: state().scope === choice()[0] ? tone().ink : tone().body,
              }}
            >
              {choice()[1]}
            </Text>
          </View>
        )}
      </Each>
    </View>
  );
}

export function Stories(p: { manage: (target: Management) => void; blocked: boolean }) {
  const folder = computed(() => {
    const f = state().filter;
    return typeof f === "object" && "Collection" in f ? f.Collection : "";
  });
  let list!: ListRef;
  const feed = computed(currentFeed);
  const streamId = () => folder() || (feed()?.remote ? feed()?.key : "") || "";
  const loading = () => !!streamId() && state().stream?.change.action.id === streamId();
  const loadError = () => (state().streamError?.[0] === streamId() ? state().streamError?.[1] : "");
  const unread = computed(() => rows().some((r) => !r.read));
  const go = (step: number) => {
    if (state().login || p.blocked) return;
    const current = article();
    const i = rows().findIndex((row) => row.id === current?.id);
    let index = i < 0 ? 0 : Math.max(0, i + step);
    if (current && i < 0) {
      // Opening a story removes it from Unread. Keep navigating from its
      // position in the same (date, id) order as the database.
      const next = rows().findIndex(
        (r) => r.time < current.time || (r.time === current.time && r.id < current.id),
      );
      index = (next < 0 ? rows().length : next) + (step < 0 ? -1 : 0);
    }
    if (rows()[index]) {
      send("select", rows()[index].id);
      list.scrollToIndex({ index, viewPosition: 0.5, animated: false });
    }
  };
  keymap.bind("alt+up", () => go(-1));
  keymap.bind("alt+down", () => go(1));
  const selection = computed(() => JSON.stringify([state().filter, state().scope, state().query]));
  effect(() => {
    selection();
    list?.scrollToOffset({ offset: 0, animated: false });
  });
  return (
    <View testID="stories" style={{ flex: 1, backgroundColor: tone().sheet }}>
      <View style={{ ...bar(14), gap: 8 }}>
        <View style={{ flex: 1, ...line }}>
          <Field
            borderless
            value={state().query}
            placeholder="搜索标题、来源和正文"
            change={(s) => send("query", s)}
          />
        </View>
        <Tool label="刷新" compact icon={"\uE72C"} disabled={state().busy} press={() => send("refresh")} />
      </View>
      <View style={{ paddingHorizontal: 14, paddingTop: 4, paddingBottom: 10, gap: 9 }}>
        <View style={{ ...line, gap: 6 }}>
          <View style={{ flex: 1, gap: 2 }}>
            <Text
              style={{
                fontWeight: "800",
                fontSize: 25,
                lineHeight: 32,
                letterSpacing: -0.5,
                numberOfLines: 1,
                color: tone().ink,
              }}
            >
              {heading()}
            </Text>
          </View>
          <Tool label="全部已读" compact press={() => send("all")} disabled={!unread()} />
        </View>
        <ScopePicker />
        <If when={!!feed() && !feed()?.remote}>
          <View style={{ ...line, gap: 6 }}>
            <Tool compact label="编辑" press={() => send("edit", feed()!.key)} />
            <Tool compact label="取消订阅" press={() => send("remove", feed()!.key)} disabled={state().busy} />
          </View>
        </If>
        <If when={state().webReady && (!!folder() || feed()?.remote || heading() === "Feedly")}>
          <View style={{ ...line, gap: 6 }}>
            <Tool
              label={folder() ? "管理文件夹" : "管理订阅源"}
              grow
              outline
              compact
              press={() => p.manage(folder() ? { page: "folders", folder: folder() } : { key: feed()?.key })}
            />
            <If when={!!folder() || !!feed()?.remote}>
              <Tool
                label={loading() ? "加载中…" : "更新文章"}
                compact
                disabled={loading()}
                press={() => send("manage", { op: "loadStream", id: streamId() })}
              />
            </If>
          </View>
        </If>
        <If
          when={
            feed()?.remote &&
            (state().connected ||
              (state().webReady &&
                state().catalog.groups.filter((g) => g.keys.includes(feed()?.key ?? "")).length <= 1))
          }
        >
          <Tool
            label="从 Feedly 文件夹移除"
            press={() => send("remove", feed()!.key)}
            disabled={state().busy || !!state().write}
          />
        </If>
        <If when={!!loadError()}>
          <Text style={{ fontSize: 13, color: tone().error }}>{loadError()}</Text>
        </If>
        <If when={!!feed()?.error}>
          <Text style={{ fontSize: 13, color: tone().error }}>{feed()?.error}</Text>
        </If>
      </View>
      <If when={rows().length === 0 && loading()}>
        <View style={{ paddingHorizontal: 18, paddingTop: 28 }}>
          <Text style={{ fontSize: 14, color: tone().muted }}>正在从 Feedly 加载文章…</Text>
        </View>
      </If>
      <If when={rows().length === 0 && !loading() && !loadError()}>
        <View style={{ paddingHorizontal: 18, paddingTop: 28, gap: 8 }}>
          <Text style={{ fontSize: 16, fontWeight: "600", color: tone().ink }}>暂无文章</Text>
          <Text style={{ fontSize: 14, lineHeight: 22, color: tone().muted }}>
            {state().query
              ? "试试更短的关键词。"
              : feeds().length
                ? "刷新订阅或切换列表。"
                : "添加订阅后，文章会显示在这里。"}
          </Text>
        </View>
      </If>
      <List
        ref={list}
        style={{ flex: 1 }}
        each={rows()}
        keyExtractor={(item) => String(item.id)}
        estimatedItemSize={136}
      >
        {(item) => <Story item={item()} />}
      </List>
    </View>
  );
}

function Start() {
  const empty = () => feeds().length === 0;
  return (
    <View style={{ flex: 1, justifyContent: "center", paddingHorizontal: 28 }}>
      <View
        style={{
          width: "100%",
          maxWidth: 420,
          alignSelf: "center",
          paddingTop: 18,
          gap: 16,
        }}
      >
        <Text style={{ fontSize: 30, fontWeight: "700", color: tone().ink }}>
          {empty() ? "开始阅读" : "选择一篇文章"}
        </Text>
        <Text style={{ fontSize: 15, lineHeight: 25, color: tone().muted }}>
          {empty()
            ? "输入网站地址，或从 OPML 文件导入已有订阅。"
            : "从左侧列表打开文章。按 Alt + ↑ 或 Alt + ↓ 切换上一篇和下一篇。"}
        </Text>
        <If when={empty()}>
          <View style={{ ...line, gap: 12 }}>
            <Tool label="添加订阅" primary press={() => send("begin", state().webReady || state().connected)} />
            <Tool label="导入订阅" outline press={() => send("opml", true)} disabled={state().busy} />
          </View>
        </If>
      </View>
    </View>
  );
}

export function Reading() {
  let page!: ScrollRef;
  const zoom = signal(18);
  const id = computed(() => article()?.id);
  effect(() => {
    id();
    page?.scrollTo({ y: 0, animated: false });
  });
  const body = () => ({
    fontFamily: font.prose,
    fontSize: zoom(),
    lineHeight: zoom() * 1.68,
    color: tone().body,
  });
  return (
    <View testID="reading" style={{ flex: 1, backgroundColor: tone().sheet, padding: 6 }}>
      <View
        style={{ flex: 1, backgroundColor: tone().paper, borderRadius: 11, overflow: "hidden", ...lift(9) }}
      >
        <If when={!article()}>
          <Start />
        </If>
        <If when={!!article()}>
          <View style={{ ...bar(11), gap: 2 }}>
            <Tool
              compact
              label={article()?.star ? "★ 已星标" : "☆ 星标"}
              selected={article()?.star}
              press={() => send("star")}
            />
            <Tool compact label={article()?.read ? "标为未读" : "标为已读"} press={() => send("read")} />
            <View style={{ flex: 1 }} />
            <Tool
              compact
              label="A−"
              hint="缩小字号"
              disabled={zoom() <= 13}
              press={() => zoom.update((v) => Math.max(13, v - 1))}
            />
            <Tool
              compact
              label="A＋"
              hint="放大字号"
              disabled={zoom() >= 30}
              press={() => zoom.update((v) => Math.min(30, v + 1))}
            />
            <Tool
              compact
              label="原文 ↗"
              disabled={!article()?.url}
              press={() => send("open", article()!.url)}
            />
          </View>
          <Scroll ref={page} style={{ flex: 1 }}>
            <View
              style={{
                width: "82%",
                maxWidth: 650,
                alignSelf: "center",
                paddingTop: 30,
                paddingBottom: 60,
                gap: 28,
              }}
            >
              <View style={{ gap: 13 }}>
                <View style={{ ...line, gap: 9, marginBottom: 4 }}>
                  <SourceMark name={article()?.source ?? ""} size={24} />
                  <Text style={{ flex: 1, fontSize: 14, fontWeight: "600", color: tone().ink }}>
                    {article()?.source}
                  </Text>
                </View>
                <Text
                  style={{
                    fontSize: 30,
                    lineHeight: 39,
                    letterSpacing: -0.55,
                    fontWeight: "800",
                    color: tone().ink,
                  }}
                >
                  {article()?.title}
                </Text>
                <View style={{ gap: 3 }}>
                  <Text style={{ fontSize: 13, fontWeight: "500", color: tone().muted }}>
                    {article()?.date}
                  </Text>
                  <If when={!!article()?.byline}>
                    <Text style={{ fontSize: 13, color: tone().muted }}>{article()?.byline}</Text>
                  </If>
                </View>
              </View>
              <If when={!!article()?.html}>
                <TextView
                  html={article()?.html}
                  selectable
                  onLinkPress={({ url }) => send("open", url)}
                  style={{ ...body(), gap: 14 }}
                />
              </If>
              <If when={!article()?.html}>
                <Text style={body()}>{article()?.body || "订阅源未提供正文。"}</Text>
              </If>
            </View>
          </Scroll>
        </If>
      </View>
    </View>
  );
}
