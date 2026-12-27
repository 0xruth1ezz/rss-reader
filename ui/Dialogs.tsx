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
import { Dialog } from "nsh/base";
import { send, state } from "./store";
import { bar, line, tone, veil } from "./theme";
import { Field, Tool } from "./Controls";

export function AddBar() {
  const draft = signal(state().draft);
  const folder = signal(state().folder);
  const mode = computed(() => state().editing ?? state().remote);
  effect(() => {
    mode();
    const initial = untracked(state);
    draft.set(initial.draft);
    folder.set(initial.folder);
  });
  const saving = () => state().busy || state().write?.change.kind === "subscription";
  const submit = () => {
    if (!saving()) send("add", [draft(), folder()]);
  };
  return (
    <View style={{ ...bar(), backgroundColor: tone().paper }}>
      <Text style={{ fontSize: 14, fontWeight: "600", color: tone().ink }}>
        {state().editing ? "编辑本地订阅" : state().remote ? "添加 Feedly 订阅" : "添加本地订阅"}
      </Text>
      <Field
        value={draft()}
        change={(v) => draft.set(v)}
        submit={submit}
        placeholder={
          state().editing ? "订阅名称" : state().remote ? "输入 RSS 或 Atom 订阅源网址" : "输入网站或订阅源网址"
        }
      />
      <View style={{ ...line, width: 190 }}>
        <Field
          value={folder()}
          change={(v) => folder.set(v)}
          submit={submit}
          placeholder={state().remote ? "Feedly 文件夹（必填）" : "文件夹（可选）"}
        />
      </View>
      <Tool label={state().editing ? "保存" : "订阅"} primary disabled={saving()} press={submit} />
      <Tool label="取消" disabled={saving()} press={() => send("cancel")} />
    </View>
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
  let lastPage = state().destination[0];
  effect(() => {
    const [step, route] = state().destination;
    if (step !== lastPage) {
      lastPage = step;
      web.command("sourcePage", route);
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
          <Text style={{ fontSize: 17, color: tone().ink, fontWeight: "700" }}>Feedly 网页阅读 · 实验功能</Text>
          <Text style={{ flex: 1, fontSize: 13, color: tone().muted, numberOfLines: 1 }}>{site()}</Text>
          <If when={state().webReady}>
            <Tool label="返回阅读器" primary press={() => send("hide")} />
          </If>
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
        />
        <Text style={{ fontSize: 14, color: tone().accent, numberOfLines: 2 }}>{state().notice}</Text>
        <If when={!state().webReady}>
          <Text style={{ fontSize: 13, color: tone().muted }}>登录后将同步已读、星标与订阅。</Text>
        </If>
      </View>
    </View>
  );
}
