import { Clipboard, computed, effect, List, Scroll, signal, Text, View } from "nsh";
import { Dialog, Select } from "nsh/base";
import { Field, Glyph, SourceMark, Tool } from "./Controls";
import { focus, line, tone, veil } from "./theme";
import { feeds, send, state, type Management, type Operation } from "./store";

const locked = () => !!state().write || state().busy;
const act = (action: Operation) => {
  if (!locked()) send("manage", action);
};
const groups = () => state().catalog.groups;
const favorite = (id: string) => state().catalog.favorites.includes(id);
const modes = [
  ["feeds", "我的订阅"],
  ["discover", "发现"],
  ["folders", "文件夹"],
  ["more", "更多"],
] as const;
type Mode = (typeof modes)[number][0];
const filters = ["全部来源", "收藏", "不活跃", "无法访问", "每月 ≥ 100 篇", "每月 < 100 篇"];
const sorts = ["名称", "更新", "频率", "阅读"];
function Label(p: { text: string; heading?: boolean }) {
  return (
    <Text
      style={{
        color: p.heading ? tone().ink : tone().muted,
        fontSize: p.heading ? 18 : 13,
        fontWeight: p.heading ? "700" : "500",
        numberOfLines: 2,
      }}
    >
      {p.text}
    </Text>
  );
}

function FilterMenu(p: {
  label: string;
  value: string;
  items: { title: string; value: string }[];
  select: (v: string) => void;
}) {
  return (
    <Select
      accessibilityLabel={p.label}
      items={p.items}
      value={p.value}
      onChange={({ value }) => {
        if (value) p.select(value);
      }}
      style={{ flex: 1 }}
      popupStyle={{
        backgroundColor: tone().paper,
        padding: 5,
        borderRadius: 9,
        borderWidth: 1,
        borderColor: tone().rule,
      }}
      itemStyle={{
        fontSize: 14,
        color: tone().body,
        paddingHorizontal: 9,
        paddingVertical: 8,
        borderRadius: 6,
      }}
      itemClass="hover:bg-black/10 selected:font-bold"
      trigger={
        <View
          style={{
            ...line,
            paddingHorizontal: 10,
            height: 36,
            borderRadius: 8,
            backgroundColor: tone().well,
            cursor: "pointer",
          }}
          focusVisibleStyle={focus()}
        >
          <Text style={{ color: tone().body, fontSize: 13, flex: 1, numberOfLines: 1 }}>
            {p.items.find((i) => i.value === p.value)?.title ?? p.label}
          </Text>
          <Glyph code={"\uE70D"} size={12} />
        </View>
      }
    />
  );
}

function OrganizerRow(p: {
  label: string;
  hint?: string;
  chosen: boolean;
  press: () => void;
  star?: boolean;
  check?: () => void;
  checked?: boolean;
}) {
  return (
    <View
      style={{
        ...line,
        marginBottom: 3,
        borderRadius: 8,
        backgroundColor: p.chosen ? tone().select : undefined,
      }}
    >
      <If when={!!p.check}>
        <Tool
          icon={p.checked ? "\uE73A" : "\uE739"}
          label={(p.checked ? "取消选择" : "选择") + p.label}
          selected={p.checked}
          compact
          press={() => p.check?.()}
        />
      </If>
      <View
        role="button"
        accessibilityLabel={"查看" + p.label}
        accessibilityState={{ selected: p.chosen }}
        style={{
          ...line,
          flex: 1,
          paddingHorizontal: 9,
          gap: 10,
          height: 54,
          borderRadius: 8,
          cursor: "pointer",
        }}
        onPress={p.press}
        focusVisibleStyle={focus()}
        hoverStyle={{ backgroundColor: tone().hover }}
      >
        <SourceMark name={p.label} size={27} />
        <View style={{ flex: 1, gap: 3 }}>
          <Text style={{ fontSize: 14, color: tone().ink, fontWeight: "600", numberOfLines: 1 }}>
            {p.label}
          </Text>
          <If when={!!p.hint}>
            <Text style={{ fontSize: 12, color: tone().muted, numberOfLines: 1 }}>{p.hint}</Text>
          </If>
        </View>
        <If when={!!p.star}>
          <Glyph code={"\uE735"} active size={14} />
        </If>
      </View>
    </View>
  );
}

function StreamTools(p: { id: string; folder?: boolean }) {
  const fav = () => favorite(p.id);
  const move = (down: boolean, favorites: boolean) => act({ op: "reorder", id: p.id, down, favorites });
  const index = () => groups().findIndex((g) => g.id === p.id);
  const rank = () => state().catalog.favorites.indexOf(p.id);
  return (
    <>
      <View style={{ ...line, gap: 5 }}>
        <Tool
          label={fav() ? "取消收藏" : "收藏"}
          compact
          selected={fav()}
          disabled={locked()}
          press={() => act({ op: "favorite", id: p.id, enabled: !fav() })}
        />
        <If when={fav()}>
          <Tool label="收藏上移" compact disabled={locked() || rank() <= 0} press={() => move(false, true)} />
          <Tool
            label="收藏下移"
            compact
            disabled={locked() || rank() >= state().catalog.favorites.length - 1}
            press={() => move(true, true)}
          />
        </If>
      </View>
      <If when={!!p.folder}>
        <View style={{ ...line, gap: 5 }}>
          <Tool compact label="上移" disabled={locked() || index() <= 0} press={() => move(false, false)} />
          <Tool
            compact
            label="下移"
            disabled={locked() || index() >= groups().length - 1}
            press={() => move(true, false)}
          />
          <Tool compact label="恢复字母排序" disabled={locked()} press={() => act({ op: "alphabetize" })} />
        </View>
      </If>
      <View style={{ ...line, gap: 4 }}>
        <Label text="标为已读" />
        <Each of={[0, 1, 7, 30]}>
          {(days) => (
            <Tool
              compact
              label={days() ? days() + " 天前" : "全部"}
              disabled={locked()}
              press={() => act({ op: "readStream", id: p.id, days: days() })}
            />
          )}
        </Each>
      </View>
    </>
  );
}

function Rename(p: { id: string; name: string; folder?: boolean }) {
  const draft = signal("");
  effect(() => {
    p.id;
    draft.set(p.name);
  });
  const apply = () => {
    if (draft().trim())
      act(
        p.folder
          ? { op: "renameFolder", id: p.id, label: draft().trim() }
          : { op: "rename", key: p.id, title: draft().trim() },
      );
  };
  return (
    <View style={{ ...line, gap: 8 }}>
      <Field
        value={draft()}
        change={(v) => draft.set(v)}
        submit={apply}
        placeholder={p.folder ? "文件夹名称" : "来源名称"}
      />
      <Tool
        label="重命名"
        outline
        disabled={locked() || !draft().trim() || draft().trim() === p.name}
        press={apply}
      />
    </View>
  );
}

function WebTools(p: { go: (route: string) => void; add: () => void }) {
  const links = [
    ["发现来源", "discover"],
    ["RSS Builder", "rss"],
    ["邮件简报", "newsletters"],
    ["关键词提醒", "alerts"],
    ["Reddit", "reddit"],
    ["社交媒体", "social"],
    ["静音过滤器", "filters"],
    ["AI Feeds", "ai"],
    ["整理个人订阅", "organize"],
    ["团队订阅", "team"],
    ["网页版导入", "opml"],
  ];
  return (
    <Scroll style={{ flex: 1 }} contentStyle={{ padding: 24, gap: 18 }}>
      <Label heading text="订阅与迁移" />
      <View style={{ ...line, gap: 10, flexWrap: "wrap" }}>
        <Tool outline label="通过 RSS 地址添加" disabled={locked()} press={p.add} />
        <Tool outline label="导入 OPML 到 Feedly" disabled={locked()} press={() => send("feedlyOpml", true)} />
        <Tool outline label="导出 Feedly OPML" disabled={locked()} press={() => send("feedlyOpml", false)} />
      </View>
      <Label heading text="在 Feedly 网页中继续" />
      <View style={{ ...line, flexWrap: "wrap", gap: 10 }}>
        <Each of={links}>
          {(link) => <Tool outline label={link()[0]} disabled={locked()} press={() => p.go(link()[1])} />}
        </Each>
      </View>
    </Scroll>
  );
}

export function Sources(p: { initial: Management; close: () => void }) {
  const tab = signal<Mode>(p.initial.page ?? "feeds");
  const query = signal("");
  const selected = signal(p.initial.key ?? "");
  const checked = signal<string[]>([]);
  const folder = signal(p.initial.folder ?? "");
  const origin = signal("");
  const status = signal(0);
  const sort = signal(0);
  const reverse = signal(false);
  const inFolder = signal("");
  const within = computed(() => groups().find((g) => g.id === inFolder()));
  const membership = computed(() => {
    const byKey = new Map<string, string[]>();
    for (const g of groups())
      for (const key of g.keys) {
        if (!byKey.has(key)) byKey.set(key, []);
        byKey.get(key)!.push(g.name);
      }
    return byKey;
  });
  const note = signal("");
  const newFolder = signal("");
  const create = () => {
    if (newFolder().trim()) act({ op: "create", label: newFolder().trim() });
  };
  const discover = () => tab() === "discover";
  const isFolder = () => tab() === "folders";
  const go = (route: string) => {
    if (!locked()) {
      p.close();
      send("webPage", route);
    }
  };
  const all = computed(() => feeds().filter((f) => f.remote));
  const detail = (id: string) => state().catalog.details[id];
  const names = computed(
    () =>
      new Map([
        ...(state().hits ?? []).map((f) => [f.key, f.title] as const),
        ...all().map((f) => [f.key, f.name] as const),
      ]),
  );
  const label = (id: string) => names().get(id) ?? id.slice(5);
  const sources = computed(() => {
    if (discover()) return (state().hits ?? []).map((h) => h.key);
    const q = query().trim().toLowerCase();
    const keys = all()
      .filter((f) => {
        const info = detail(f.key);
        if (within() && !within()?.keys.includes(f.key)) return false;
        if (q && ![f.name, f.key, ...(membership().get(f.key) ?? [])].join(" ").toLowerCase().includes(q))
          return false;
        const dormant = info && ["dormant", "dead.notaccessed", "dead.notpro"].includes(info.state);
        const active = info && (!info.state || info.state === "alive");
        switch (status()) {
          case 1:
            return favorite(f.key);
          case 2:
            return dormant || (!info?.state && !!info?.updated && Date.now() - info.updated > 90 * 86400000);
          case 3:
            return !dormant && (!!info?.state?.startsWith("dead") || info?.state === "invalidPaidPlan");
          case 4:
            return active && info.velocity != null && info.velocity * 4.5 >= 100;
          case 5:
            return active && info.velocity != null && info.velocity * 4.5 < 100;
          default:
            return true;
        }
      })
      .map((f) => f.key);
    const score = (k: string) =>
      [
        status() === 1 ? -state().catalog.favorites.indexOf(k) : 0,
        detail(k)?.updated,
        detail(k)?.velocity,
        detail(k)?.reads,
      ][sort()] ?? -1;
    keys.sort((a, b) => score(b) - score(a) || label(a).localeCompare(label(b)));
    return reverse() ? keys.reverse() : keys;
  });
  const active = computed(() => (sources().includes(selected()) ? selected() : (sources()[0] ?? "")));
  const picked = computed(() => checked().filter((k) => sources().includes(k)));
  const keys = computed(() => (picked().length ? picked() : active() ? [active()] : []));
  const single = () => keys().length === 1;
  const key = () => keys()[0] ?? "";
  const subscribed = () => all().some((f) => f.key === key());
  const currentFolder = computed(() => groups().find((g) => g.id === folder()) ?? groups()[0]);
  const common = computed(() =>
    groups().filter((g) => keys().length > 0 && keys().every((k) => g.keys.includes(k))),
  );
  const from = computed(
    () => common().find((g) => g.id === origin()) ?? (common().length === 1 ? common()[0] : undefined),
  );
  const assign = (target: string | null, remove: boolean) =>
    act({ op: "assign", from: remove ? (from()?.id ?? null) : null, to: target ? [target] : [], keys: keys() });
  const targets = signal<string[] | null>(null);
  const selection = computed(() => JSON.stringify(keys()));
  effect(() => {
    selection();
    targets.set(null);
  });
  const applyGroups = () => {
    const to = targets();
    if (!locked() && to?.length) {
      act({ op: "organize", keys: keys(), to });
      targets.set(null);
    }
  };
  const website = () => detail(key())?.website || state().hits?.find((h) => h.key === key())?.website;
  const search = () => {
    if (query().trim().length >= 2) {
      selected.set("");
      checked.set([]);
      act({ op: "search", query: query().trim() });
    }
  };
  function switchTo(next: Mode) {
    tab.set(next);
    query.set("");
    checked.set([]);
    status.set(0);
    note.set("");
    inFolder.set("");
    reverse.set(false);
  }
  function hint(k: string) {
    if (discover()) return (all().some((f) => f.key === k) ? "已关注 · " : "") + k.slice(5);
    const info = detail(k);
    const meta =
      sort() === 1 && info?.updated && Math.abs(info.updated) <= 8640000000000000
        ? new Date(info.updated).toISOString().slice(0, 10)
        : sort() === 2 && info?.velocity != null
          ? Math.round(4.5 * Math.max(0, info.velocity)) + " 篇 / 月"
          : sort() === 3 && info?.reads != null
            ? "近月阅读 " + info.reads
            : "";
    return [meta, ...(membership().get(k) ?? [])].filter(Boolean).join(" · ") || k.slice(5);
  }
  return (
    <Dialog
      open={true}
      autoFocus={false}
      accessibilityLabel="管理 Feedly 订阅源"
      onOpenChange={({ open }) => {
        if (!open) p.close();
      }}
      style={veil()}
    >
      <View
        style={{
          width: "94%",
          height: "92%",
          maxWidth: 1120,
          maxHeight: 835,
          backgroundColor: tone().paper,
          borderRadius: 14,
          overflow: "hidden",
        }}
      >
        <View
          style={{
            ...line,
            height: 64,
            paddingHorizontal: 22,
            gap: 8,
            borderBottomWidth: 1,
            borderColor: tone().rule,
          }}
        >
          <View style={{ flex: 1 }}>
            <Label heading text="管理订阅源" />
          </View>
          <Each of={modes}>
            {(m) => <Tool label={m()[1]} selected={tab() === m()[0]} press={() => switchTo(m()[0])} />}
          </Each>
          <View style={{ width: 16 }} />
          <Tool label="完成" primary press={p.close} />
        </View>
        <If when={tab() === "more"}>
          <WebTools
            go={go}
            add={() => {
              p.close();
              send("begin", true);
            }}
          />
        </If>
        <If when={tab() !== "more"}>
          <View style={{ flex: 1, flexDirection: "row" }}>
            <View style={{ width: "44%", backgroundColor: tone().sheet, padding: 14, gap: 9 }}>
              <If when={isFolder()}>
                <View style={{ ...line, gap: 8 }}>
                  <Field
                    value={newFolder()}
                    change={(v) => newFolder.set(v)}
                    submit={create}
                    placeholder="新文件夹名称"
                  />
                  <Tool label="创建" outline disabled={locked() || !newFolder().trim()} press={create} />
                </View>
                <View style={{ ...line, gap: 4, flexWrap: "wrap" }}>
                  <Tool
                    label={state().catalog.show_empty ? "隐藏空文件夹" : "显示空文件夹"}
                    compact
                    disabled={locked()}
                    press={() => act({ op: "showEmpty", enabled: !state().catalog.show_empty })}
                  />
                  <View style={{ flex: 1 }} />
                  <Tool label="全部展开" compact press={() => send("collapseGroups", false)} />
                  <Tool label="全部收起" compact press={() => send("collapseGroups", true)} />
                </View>
                <Scroll style={{ flex: 1 }}>
                  <Each of={groups()}>
                    {(g) => (
                      <OrganizerRow
                        label={g().name}
                        chosen={currentFolder()?.id === g().id}
                        hint={g().keys.length + " 个订阅源"}
                        star={favorite(g().id)}
                        press={() => folder.set(g().id)}
                      />
                    )}
                  </Each>
                </Scroll>
              </If>
              <If when={!isFolder()}>
                <View style={{ ...line, gap: 8 }}>
                  <Field
                    value={query()}
                    change={(v) => {
                      query.set(v);
                      checked.set([]);
                    }}
                    submit={() => {
                      if (discover()) search();
                    }}
                    placeholder={discover() ? "输入网站地址或关键词" : "搜索订阅源或文件夹"}
                  />
                  <If when={discover()}>
                    <Tool
                      label="搜索"
                      primary
                      disabled={locked() || query().trim().length < 2}
                      press={search}
                    />
                  </If>
                </View>
                <If when={!discover()}>
                  <View style={{ ...line, gap: 4 }}>
                    <FilterMenu
                      label="按文件夹筛选"
                      value={within()?.id ?? "*"}
                      items={[
                        { title: "所有文件夹", value: "*" },
                        ...groups().map((g) => ({ title: g.name, value: g.id })),
                      ]}
                      select={(value) => {
                        checked.set([]);
                        inFolder.set(value);
                        origin.set(value);
                      }}
                    />
                    <FilterMenu
                      label="按活跃度筛选"
                      value={String(status())}
                      items={filters.map((title, i) => ({ title, value: String(i) }))}
                      select={(value) => {
                        checked.set([]);
                        status.set(Number(value));
                        sort.set(0);
                        reverse.set(false);
                      }}
                    />
                    <Tool
                      compact
                      icon={"\uE72C"}
                      label="刷新订阅与统计"
                      disabled={locked()}
                      press={() => act({ op: "refreshCatalog" })}
                    />
                  </View>
                  <View style={{ ...line, gap: 5 }}>
                    <Tool
                      label={picked().length ? "清空选择" : "全选"}
                      compact
                      disabled={!sources().length}
                      press={() => checked.set(picked().length ? [] : sources())}
                    />
                    <View style={{ flex: 1 }} />
                    <Each of={sorts}>
                      {(name, i) => (
                        <Tool
                          compact
                          selected={sort() === i()}
                          label={
                            (!i() && status() === 1 ? "顺序" : name()) +
                            (sort() === i() ? (reverse() === !!i() ? " ↑" : " ↓") : "")
                          }
                          press={() => {
                            reverse.set(sort() === i() && !reverse());
                            sort.set(i());
                          }}
                        />
                      )}
                    </Each>
                  </View>
                </If>
                <If when={!sources().length}>
                  <Label text={discover() && !state().hits ? "搜索并关注新的来源" : "没有匹配的订阅源"} />
                </If>
                <List style={{ flex: 1 }} each={sources()} keyExtractor={(id) => id} estimatedItemSize={57}>
                  {(k) => (
                    <OrganizerRow
                      label={label(k())}
                      hint={hint(k())}
                      star={favorite(k())}
                      chosen={picked().length ? picked().includes(k()) : active() === k()}
                      checked={picked().includes(k())}
                      check={
                        discover()
                          ? undefined
                          : () =>
                              checked.update((ids) =>
                                ids.includes(k()) ? ids.filter((v) => v !== k()) : [...ids, k()],
                              )
                      }
                      press={() => {
                        checked.set([]);
                        selected.set(k());
                        note.set("");
                        origin.set("");
                      }}
                    />
                  )}
                </List>
              </If>
            </View>
            <Scroll style={{ flex: 1 }} contentStyle={{ padding: 22, gap: 12 }}>
              <If when={isFolder() && !!currentFolder()}>
                <Label heading text={currentFolder()!.name} />
                <Rename folder id={currentFolder()!.id} name={currentFolder()!.name} />
                <StreamTools folder id={currentFolder()!.id} />
                <View style={{ ...line, gap: 6, flexWrap: "wrap" }}>
                  <Tool
                    label="查看文件夹"
                    outline
                    press={() => {
                      send("filter", { Collection: currentFolder()!.id });
                      p.close();
                    }}
                  />
                  <Tool
                    label="Feedly 设置 ↗"
                    disabled={locked()}
                    press={() => go("folder:" + currentFolder()!.id)}
                  />
                  <Tool
                    label="网页版整理 ↗"
                    disabled={locked()}
                    press={() => go("organize:" + currentFolder()!.id)}
                  />
                  <Tool
                    label="删除文件夹"
                    disabled={locked()}
                    press={() => act({ op: "deleteFolder", id: currentFolder()!.id })}
                  />
                </View>
                <Each of={currentFolder()!.keys}>
                  {(item) => (
                    <OrganizerRow
                      label={label(item())}
                      chosen={false}
                      press={() => {
                        selected.set(item());
                        origin.set(currentFolder()!.id);
                        switchTo("feeds");
                      }}
                    />
                  )}
                </Each>
              </If>
              <If when={!isFolder() && !!keys().length}>
                <Label heading text={single() ? label(key()) : "已选 " + keys().length + " 个订阅源"} />
                <If when={single() && subscribed()}>
                  <Rename id={key()} name={label(key())} />
                </If>
                <If when={single()}>
                  <View style={{ ...line, gap: 3, flexWrap: "wrap" }}>
                    <If when={!!website()}>
                      <Tool compact label="访问网站 ↗" press={() => send("open", website()!)} />
                    </If>
                    <If when={/^feed\/https?:\/\//.test(key())}>
                      <Tool
                        compact
                        label="复制 RSS 地址"
                        press={() => {
                          Clipboard.writeText(key().slice(5)).then(
                            (result) => note.set(result === "failed" ? "无法复制地址" : "地址已复制"),
                            () => note.set("无法复制地址"),
                          );
                        }}
                      />
                    </If>
                    <Tool compact label="相似来源 ↗" disabled={locked()} press={() => go("similar:" + key())} />
                    <Tool compact label="打开来源 ↗" disabled={locked()} press={() => go("source:" + key())} />
                  </View>
                  <If when={subscribed()}>
                    <StreamTools id={key()} />
                  </If>
                </If>
                <View style={{ ...line, gap: 8, borderTopWidth: 1, borderColor: tone().rule, paddingTop: 8 }}>
                  <View style={{ flex: 1 }}>
                    <Label text="所属文件夹" />
                  </View>
                  <If when={!discover() && groups().length > 0}>
                    <Tool
                      compact
                      label={targets() ? "取消整理" : "重新整理"}
                      selected={!!targets()}
                      disabled={locked()}
                      press={() => targets.set(targets() ? null : common().map((g) => g.id))}
                    />
                  </If>
                  <Tool compact label="新建文件夹" press={() => switchTo("folders")} />
                </View>
                <If when={!!targets()}>
                  <Label text="选择要保留的文件夹。应用后将从其他个人文件夹中移除所选来源。" />
                  <Each of={groups()}>
                    {(g) => (
                      <Tool
                        label={g().name}
                        selected={!!targets()?.includes(g().id)}
                        press={() =>
                          targets.update((ids) =>
                            !ids
                              ? null
                              : ids.includes(g().id)
                                ? ids.filter((id) => id !== g().id)
                                : [...ids, g().id],
                          )
                        }
                      />
                    )}
                  </Each>
                  <Tool
                    primary
                    label="应用到所选来源"
                    disabled={locked() || !targets()?.length}
                    press={applyGroups}
                  />
                </If>
                <Each of={targets() ? [] : groups()}>
                  {(g) => (
                    <View style={{ ...line, gap: 4 }}>
                      <Text style={{ flex: 1, color: tone().ink, fontSize: 14, numberOfLines: 1 }}>
                        {g().name}
                      </Text>
                      <If when={common().some((c) => c.id === g().id)}>
                        <Tool
                          compact
                          selected={from()?.id === g().id}
                          label={from()?.id === g().id ? "原位置" : "设为原位置"}
                          press={() => origin.set(g().id)}
                        />
                        <Tool
                          compact
                          disabled={locked()}
                          label="移除"
                          hint={"从" + g().name + "移除"}
                          press={() => act({ op: "assign", from: g().id, to: [], keys: keys() })}
                        />
                      </If>
                      <If when={!common().some((c) => c.id === g().id)}>
                        <If when={!!from()}>
                          <Tool
                            compact
                            disabled={locked()}
                            label="移到此处"
                            hint={"移到" + g().name}
                            press={() => assign(g().id, true)}
                          />
                        </If>
                        <Tool
                          compact
                          outline
                          disabled={locked()}
                          label={single() && !subscribed() ? "关注" : "添加到此处"}
                          hint={"添加到" + g().name}
                          press={() => assign(g().id, false)}
                        />
                      </If>
                    </View>
                  )}
                </Each>
                <If when={!discover() && !targets()}>
                  <View
                    style={{ ...line, gap: 8, borderTopWidth: 1, borderColor: tone().rule, paddingTop: 10 }}
                  >
                    <Tool
                      label="取消关注"
                      outline
                      disabled={locked()}
                      press={() => act({ op: "unfollow", keys: keys() })}
                    />
                    <If when={single()}>
                      <Tool
                        label="网页版整理 ↗"
                        disabled={locked()}
                        press={() => go(from() ? "organize:" + from()!.id : "organize")}
                      />
                    </If>
                  </View>
                </If>
              </If>
            </Scroll>
          </View>
        </If>
        <If when={!!state().writeError || !!state().status || !!state().write || !!note()}>
          <View
            style={{ ...line, gap: 8, paddingHorizontal: 18, minHeight: 38, backgroundColor: tone().inset }}
          >
            <Text
              style={{
                fontSize: 13,
                flex: 1,
                numberOfLines: 2,
                color: state().writeError ? tone().error : tone().body,
              }}
            >
              {state().write ? "正在同步…" : state().writeError || state().status || note()}
            </Text>
            <If when={!!state().writeError}>
              <Tool label="刷新核对" disabled={locked()} press={() => send("sync")} />
            </If>
          </View>
        </If>
      </View>
    </Dialog>
  );
}
