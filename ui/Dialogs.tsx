import {
  cleanup,
  computed,
  effect,
  untracked,
  nativeComponent,
  type NativeComponentRef,
  signal,
  Text,
  View,
} from "nsh";
import { Dialog, Input, Select } from "nsh/base";
import { send, state } from "./store";
import { focus, line, tone, veil } from "./theme";
import { Field, Tool } from "./Controls";

export function AddDialog() {
  const draft = signal(state().draft);
  const folder = signal(state().folder);
  const saving = () => state().busy || !!state().write;
  const remote = () => state().remote;
  const title = () => (state().editing ? "编辑本地订阅" : remote() ? "添加 Feedly 订阅" : "添加本地订阅");
  const placeholder = () =>
    state().editing ? "订阅名称" : remote() ? "输入 RSS 或 Atom 订阅源网址" : "输入网站或订阅源网址";
  const count = computed(
    () =>
      new Set(
        draft()
          .split(/[\r\n]/)
          .map((v) => v.trim())
          .filter(Boolean),
      ).size,
  );
  const submit = () => {
    if (!saving() && draft().trim()) send("add", [draft(), folder()]);
  };
  const cancel = () => {
    if (!saving()) send("cancel");
  };
  const folders = computed(() => state().catalog.groups.map((g) => ({ title: g.name, value: g.id })));
  // Keep a multiline paste separate from the single local URL, including its folder.
  let otherDraft = "";
  let otherFolder = "";
  const changeAccount = (value: boolean) => {
    if (value !== remote() && !saving()) {
      const previous = draft();
      const previousFolder = folder();
      draft.set(otherDraft);
      folder.set(otherFolder);
      otherDraft = previous;
      otherFolder = previousFolder;
      send("begin", value);
    }
  };
  const error = () => state().status || (remote() ? state().writeError : "");
  return (
    <Dialog
      open={true}
      accessibilityLabel={title()}
      onOpenChange={({ open }) => {
        if (!open) cancel();
      }}
      style={veil()}
    >
      <View
        testID="add-dialog"
        style={{ width: 520, backgroundColor: tone().paper, borderRadius: 15, padding: 24, gap: 16 }}
      >
        <View style={{ ...line, gap: 8 }}>
          <Text style={{ flex: 1, fontSize: 19, color: tone().ink, fontWeight: "700" }}>{title()}</Text>
          <If when={!state().editing && (state().webReady || state().connected)}>
            <Tool label="Feedly" selected={remote()} disabled={saving()} press={() => changeAccount(true)} />
            <Tool label="本地" selected={!remote()} disabled={saving()} press={() => changeAccount(false)} />
          </If>
        </View>
        <View style={{ gap: 8 }}>
          <View style={line}>
            <Text style={{ flex: 1, fontSize: 13, color: tone().muted }}>
              {remote() ? "每行一个 RSS 或 Atom 地址" : state().editing ? "订阅名称" : "网站或订阅源地址"}
            </Text>
            <If when={remote() && count() > 0}>
              <Text style={{ color: tone().accent, fontSize: 13 }}>{count() + " 个地址"}</Text>
            </If>
          </View>
          <Input
            testID="add-address"
            value={draft()}
            placeholder={placeholder()}
            accessibilityLabel={placeholder()}
            autoFocus
            autoCorrect={false}
            multiline={remote()}
            submitBehavior={remote() ? "newline" : "submit"}
            readonly={saving()}
            onChange={({ value }) => draft.set(value)}
            onSubmit={() => {
              if (!remote()) submit();
            }}
            style={{
              height: remote() ? 136 : 42,
              borderRadius: 8,
              backgroundColor: tone().well,
              color: tone().ink,
              borderWidth: 1,
              borderColor: tone().field,
              paddingHorizontal: 12,
              paddingVertical: 10,
              fontSize: 14,
            }}
            focusStyle={focus()}
          />
        </View>
        <View style={{ gap: 8 }}>
          <Text style={{ fontSize: 13, color: tone().muted }}>文件夹</Text>
          <View style={{ ...line, gap: 8 }}>
            <Field
              value={folder()}
              change={(v) => folder.set(v)}
              submit={submit}
              placeholder={remote() ? "Feedly 文件夹（必填）" : "文件夹（可选）"}
            />
            <If when={remote() && folders().length > 0}>
              <Select
                items={folders()}
                accessibilityLabel="选择已有文件夹"
                disabled={saving()}
                value={state().catalog.groups.find((g) => g.name === folder())?.id ?? null}
                onChange={({ value }) => {
                  const g = state().catalog.groups.find((g) => g.id === value);
                  if (g) folder.set(g.name);
                }}
                popupStyle={{
                  minWidth: 190,
                  backgroundColor: tone().paper,
                  padding: 6,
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
                itemClass="hover:bg-black/10"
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
                    <Text style={{ fontSize: 13, color: tone().body }}>选择已有文件夹</Text>
                  </View>
                }
              />
            </If>
          </View>
        </View>
        <If when={!!error()}>
          <Text style={{ fontSize: 13, color: tone().error, numberOfLines: 2 }}>{error()}</Text>
        </If>
        <View style={{ ...line, gap: 10, justifyContent: "flex-end" }}>
          <Tool label="取消" disabled={saving()} press={cancel} />
          <Tool
            label={saving() ? "处理中…" : state().editing ? "保存" : "订阅"}
            primary
            disabled={saving() || !draft().trim()}
            press={submit}
          />
        </View>
      </View>
    </Dialog>
  );
}

const SignIn = nativeComponent<{}, { origin: string; failure: string; authorized: number }>(
  "reader/FeedlySignIn",
  { props: [], events: ["origin", "failure", "authorized"] },
);
export function ApiDialog() {
  const manual = signal(!state().oauth);
  const token = signal("");
  const site = signal("正在连接授权服务…");
  const message = signal("");
  const submitted = signal(false);
  function submit() {
    submitted.set(true);
    send("token", token());
    token.set("");
  }
  function toggle() {
    message.set("");
    token.set("");
    submitted.set(false);
    manual.update((v) => !v);
  }
  return (
    <Dialog
      open={true}
      autoFocus={false}
      accessibilityLabel="Feedly API 登录"
      onOpenChange={({ open }) => {
        if (!open) send("dismiss");
      }}
      style={veil()}
    >
      <View
        style={{
          backgroundColor: tone().paper,
          width: manual() ? "62%" : "86%",
          maxWidth: manual() ? 640 : 1250,
          height: manual() ? undefined : "92%",
          padding: 24,
          gap: 18,
          borderRadius: 13,
        }}
      >
        <View style={{ ...line, gap: 12 }}>
          <Text style={{ color: tone().ink, fontWeight: "700", fontSize: 20 }}>登录 Feedly</Text>
          <Text style={{ flex: 1, numberOfLines: 1, fontSize: 13, color: tone().muted }}>
            {manual() ? "" : site()}
          </Text>
          <If when={state().oauth}>
            <Tool label={manual() ? "使用网页登录" : "使用访问令牌"} press={toggle} />
          </If>
          <Tool label="取消" press={() => send("dismiss")} />
        </View>
        <If when={!manual()}>
          <SignIn
            style={{ flex: 1 }}
            focusable
            onOrigin={(v) => site.set(v)}
            onFailure={(v) => message.set(v)}
            onAuthorized={(ticket) => send("authorized", ticket)}
          />
        </If>
        <If when={manual()}>
          <Text style={{ color: tone().body, fontSize: 15, lineHeight: 24 }}>
            {state().oauth
              ? "使用 Feedly 为你签发的 API 访问令牌。"
              : "此安装尚未配置 Feedly OAuth。可使用已有的 Feedly API 访问令牌，或导入 OPML。"}
          </Text>
          <View style={{ ...line, gap: 10 }}>
            <Field
              masked
              value={token()}
              change={(value) => {
                submitted.set(false);
                token.set(value);
              }}
              submit={submit}
              placeholder="Feedly API 访问令牌"
            />
            <Tool label="连接并同步" primary press={submit} />
          </View>
        </If>
        <If when={submitted() || !!message()}>
          <Text style={{ fontSize: 14, color: tone().error }}>{submitted() ? state().status : message()}</Text>
        </If>
        <Text style={{ fontSize: 13, color: tone().muted }}>
          {manual()
            ? "令牌只在本次运行期间使用。到期后请重新授权。"
            : "授权完成后将同步订阅、文章、已读和星标。"}
        </Text>
        <View style={{ ...line, gap: 10, borderTopWidth: 1, paddingTop: 14, borderColor: tone().rule }}>
          <Tool
            label="导入 OPML 到本地"
            outline
            press={() => {
              send("dismiss");
              send("opml", true);
            }}
          />
          <Text style={{ fontSize: 13, color: tone().muted }}>仅导入订阅，不会与 Feedly 同步。</Text>
        </View>
      </View>
    </Dialog>
  );
}

type WebEvents = {
  origin: string;
  failure: string;
  generation: number;
  "need-profile": number;
  "need-folders": number;
  expired: null;
  batch: unknown;
  unavailable: number;
  written: [number, number];
  results: [number, unknown[]];
  toolResult: [number, unknown];
};
const Web = nativeComponent<{ profile: string }, WebEvents>("reader/FeedlyWeb", {
  props: ["profile"],
  events: [
    "origin",
    "failure",
    "generation",
    "need-profile",
    "need-folders",
    "expired",
    "batch",
    "unavailable",
    "written",
    "results",
    "toolResult",
  ],
});

// Keep this native view mounted so background loads and foreground reading share a controller.
export function WebDialog() {
  let web!: NativeComponentRef;
  const site = signal("正在连接 Feedly…");
  let last = state().load[0];
  effect(() => {
    const [step, user] = state().load;
    if (last !== step) {
      last = step;
      web.command("all", user);
    }
  });
  const ticket = computed(() => state().write?.ticket);
  effect(() => {
    if (!ticket()) return;
    const job = untracked(state).write;
    if (!job) return;
    const receipt = [job.generation, job.ticket];
    web.command("write", job);
    const timer = setInterval(() => web.command("poll", receipt), 450);
    cleanup(() => clearInterval(timer));
  });
  // Keep the selected article stream independent from pending read/star writes.
  const reading = computed(() => state().stream?.ticket);
  effect(() => {
    if (!reading()) return;
    const job = untracked(state).stream;
    if (!job) return;
    web.command("stream", job);
    const timer = setInterval(() => web.command("pollStream", [job.generation, job.ticket]), 450);
    cleanup(() => clearInterval(timer));
  });
  const notify = (key: keyof WebEvents) => (data: unknown) => send("webEvent", [key, data]);
  return (
    <View
      class={state().login ? "" : "invisible pointer-events-none"}
      style={{ ...veil(), position: "absolute", top: 0, left: 0, right: 0, bottom: 0, zIndex: 10 }}
    >
      <View
        style={{
          width: "90%",
          height: "93%",
          padding: 16,
          backgroundColor: tone().paper,
          gap: 10,
          borderRadius: 13,
        }}
      >
        <View style={{ ...line, gap: 10 }}>
          <Text style={{ fontSize: 17, color: tone().ink, fontWeight: "700" }}>登录 Feedly 账户</Text>
          <Text style={{ flex: 1, fontSize: 13, color: tone().muted, numberOfLines: 1 }}>{site()}</Text>
          <Tool label="重新载入" outline press={() => web.command("home", null)} />
          <Tool label="断开连接" press={() => send("disconnect")} />
        </View>
        <Web
          ref={web}
          testID="feedly-web"
          profile={state().profile ?? ""}
          style={{ flex: 1 }}
          focusable={state().login}
          onOrigin={(v) => site.set(v)}
          onGeneration={notify("generation")}
          onFailure={notify("failure")}
          onNeed-profile={notify("need-profile")}
          onNeed-folders={notify("need-folders")}
          onExpired={notify("expired")}
          onBatch={notify("batch")}
          onUnavailable={notify("unavailable")}
          onWritten={notify("written")}
          onResults={notify("results")}
          onToolResult={notify("toolResult")}
        />
        <Text style={{ fontSize: 14, color: tone().accent, numberOfLines: 2 }}>{state().notice}</Text>
        <If when={!state().webReady}>
          <Text style={{ fontSize: 13, color: tone().muted }}>登录后将同步已读、星标与订阅。</Text>
        </If>
      </View>
    </View>
  );
}
