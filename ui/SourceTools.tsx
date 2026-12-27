import { Clipboard, computed, Scroll, signal, Text, View } from "nsh";
import { Field, FilterMenu, Tool } from "./Controls";
import { line, tone } from "./theme";
import { send, state, type Operation } from "./store";

const tools = ["添加与迁移", "RSS Builder", "邮件简报", "AI Feeds", "静音过滤器", "团队订阅"];
const locked = () => !!state().write || state().busy;
const act = (action: Operation) => {
  if (!locked()) send("manage", action);
};

export function SourceTools(p: { add: () => void }) {
  const tab = signal(0);
  const title = signal("");
  const entry = signal("");
  const css = signal("");
  const target = signal("");
  const scope = signal("");
  const team = signal("");
  const copied = signal("");
  const folders = computed(() => state().catalog.groups.map((g) => ({ title: g.name, value: g.id })));
  const current = () => folders().find((f) => f.value === target())?.value ?? folders()[0]?.value ?? "";
  const inputs = computed(() => folders().filter((g) => g.value !== current()));
  const input = () => inputs().find((g) => g.value === scope())?.value ?? inputs()[0]?.value ?? "";
  const address = () => {
    const v = state().toolResult;
    return v?.kind === "newsletter" ? v.email : "";
  };
  const rules = () => {
    const v = state().toolResult;
    return v?.kind === "mutes" && v.id === current() ? v.items : [];
  };
  const teams = () => {
    const v = state().toolResult;
    return v?.kind === "teams" ? v.groups : [];
  };
  const selectedTeam = () => teams().find((g) => g.id === team()) ?? teams()[0];
  const save = () => {
    const base = { id: current(), title: title().trim() };
    if (tab() === 1) act({ ...base, op: "website", url: entry().trim(), selector: css().trim() });
    if (tab() === 2) {
      copied.set("");
      act({ ...base, op: "newsletter" });
    }
    if (tab() === 3) act({ ...base, op: "aiFeed", scope: input(), query: entry().trim() });
    if (tab() === 4) act({ op: "mutes", id: current(), term: entry().trim() });
  };
  return (
    <View style={{ flex: 1, flexDirection: "row" }}>
      <View style={{ width: 210, backgroundColor: tone().sheet, padding: 14, gap: 4 }}>
        <Each of={tools}>
          {(name, i) => (
            <Tool
              label={name()}
              selected={tab() === i()}
              press={() => {
                tab.set(i());
                title.set("");
                entry.set("");
                css.set("");
                copied.set("");
              }}
            />
          )}
        </Each>
      </View>
      <Scroll style={{ flex: 1 }} contentStyle={{ padding: 24, gap: 16 }}>
        <Text style={{ fontSize: 18, fontWeight: "700", color: tone().ink }}>{tools[tab()]}</Text>
        <If when={tab() === 0}>
          <View style={{ ...line, flexWrap: "wrap", gap: 9 }}>
            <Tool primary label="批量添加 RSS" disabled={locked()} press={p.add} />
            <Tool
              outline
              label="导入 OPML 到 Feedly"
              disabled={locked()}
              press={() => send("feedlyOpml", true)}
            />
            <Tool
              outline
              label="导出 Feedly OPML"
              disabled={locked()}
              press={() => send("feedlyOpml", false)}
            />
          </View>
        </If>
        <If when={tab() > 0 && tab() < 5}>
          <Text style={{ color: tone().muted, fontSize: 14 }}>
            {
              [
                "",
                "从网页生成订阅源，可指定文章链接的 CSS 选择器。",
                "生成专用接收地址并添加到文件夹。用该地址注册邮件简报。",
                "跟踪来源文件夹中提及关键词的文章，保存到另一个文件夹。",
                "隐藏所选文件夹中提及关键词的文章。",
              ][tab()]
            }
          </Text>
          <View style={line}>
            <Text style={{ width: 100, color: tone().body, fontSize: 14 }}>目标文件夹</Text>
            <FilterMenu
              label="选择目标文件夹"
              items={folders()}
              value={current()}
              select={(v) => target.set(v)}
            />
          </View>
          <If when={!current()}>
            <Text style={{ color: tone().muted }}>请先到「文件夹」创建文件夹。</Text>
          </If>
          <If when={tab() === 3}>
            <View style={line}>
              <Text style={{ width: 100, color: tone().body, fontSize: 14 }}>来源文件夹</Text>
              <FilterMenu
                label="选择来源文件夹"
                items={inputs()}
                value={input()}
                select={(v) => scope.set(v)}
              />
            </View>
          </If>
          <If when={tab() !== 4}>
            <View style={line}>
              <Field value={title()} placeholder="订阅源名称" change={(v) => title.set(v)} />
            </View>
          </If>
          <If when={tab() !== 2}>
            <View style={line}>
              <Field
                value={entry()}
                placeholder={tab() === 1 ? "网页完整地址" : "关键词"}
                change={(v) => entry.set(v)}
              />
            </View>
          </If>
          <If when={tab() === 1}>
            <View style={line}>
              <Field value={css()} placeholder="CSS 选择器（可选）" change={(v) => css.set(v)} />
            </View>
          </If>
          <View style={{ ...line, gap: 9 }}>
            <Tool
              label={["", "创建 RSS 订阅", "生成地址并订阅", "创建 AI Feed", "添加静音规则"][tab()]}
              primary
              disabled={
                locked() ||
                !current() ||
                (tab() !== 4 && !title().trim()) ||
                (tab() !== 2 && !entry().trim()) ||
                (tab() === 3 && !input())
              }
              press={save}
            />
            <If when={tab() === 4}>
              <Tool
                label="读取规则"
                outline
                disabled={locked() || !current()}
                press={() => act({ op: "mutes", id: current() })}
              />
            </If>
          </View>
          <If when={tab() === 2 && !!address()}>
            <View style={{ ...line, gap: 8 }}>
              <Text style={{ flex: 1, color: tone().body, fontSize: 15 }}>{address()}</Text>
              <Tool
                outline
                label={copied() || "复制地址"}
                press={() =>
                  Clipboard.writeText(address()).then((r) =>
                    copied.set(r === "written" ? "已复制" : "复制失败"),
                  )
                }
              />
            </View>
          </If>
          <If when={tab() === 4}>
            <Each of={rules()}>
              {(item) => (
                <View style={line}>
                  <Text style={{ flex: 1, color: tone().body }}>{item()[1]}</Text>
                  <Tool
                    compact
                    label="删除规则"
                    disabled={locked()}
                    press={() => act({ op: "mutes", id: current(), remove: item()[0] })}
                  />
                </View>
              )}
            </Each>
          </If>
        </If>
        <If when={tab() === 5}>
          <View style={{ ...line, gap: 9 }}>
            <Tool outline label="读取团队文件夹" disabled={locked()} press={() => act({ op: "teams" })} />
            <If when={!!selectedTeam()}>
              <FilterMenu
                label="选择团队文件夹"
                items={teams().map((g) => ({ title: g.label, value: g.id }))}
                value={selectedTeam()?.id ?? ""}
                select={(v) => team.set(v)}
              />
            </If>
          </View>
          <If when={!!selectedTeam()}>
            <View style={{ ...line, gap: 9 }}>
              <Field value={entry()} change={(v) => entry.set(v)} placeholder="RSS 或 Atom 完整地址" />
              <Tool
                primary
                label="添加到团队"
                disabled={locked() || !entry().trim()}
                press={() =>
                  act({ op: "teamSource", id: selectedTeam()!.id, key: "feed/" + entry().trim(), add: true })
                }
              />
            </View>
            <Each of={selectedTeam()?.feeds ?? []}>
              {(f) => (
                <View style={line}>
                  <Text style={{ flex: 1, color: tone().body, numberOfLines: 1 }}>{f()[1]}</Text>
                  <Tool
                    label="从团队移除"
                    compact
                    disabled={locked()}
                    press={() => act({ op: "teamSource", id: selectedTeam()!.id, key: f()[0], add: false })}
                  />
                </View>
              )}
            </Each>
          </If>
        </If>
      </Scroll>
    </View>
  );
}
