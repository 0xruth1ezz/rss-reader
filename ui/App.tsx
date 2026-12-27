import { cleanup, effect, keymap, mount, signal, Text, untracked, View } from "nsh";
import { Application, currentWindow, Tray, Window } from "nsh/desktop";
import { ResizablePanel, ResizablePanelGroup } from "nsh/base";
import { Sources } from "./Sources";
import { send, state, type Management } from "./store";
import { Sidebar } from "./Sidebar";
import { Stories, Reading } from "./Reading";
import { AddDialog, WebDialog, ApiDialog } from "./Dialogs";
import { line, tone } from "./theme";
import { Tool } from "./Controls";

import { WidthEditor, dividerWidth, minimum, maximum, clamp } from "./Widths";

function Workspace() {
  const window = currentWindow();
  const show = () => window.focus();
  Tray.set({
    tooltip: "NetNewsWire",
    onClick: show,
    menu: [
      { label: "打开 NetNewsWire", onSelect: show },
      { type: "separator" },
      { label: "退出 NetNewsWire", onSelect: () => Application.quit() },
    ],
  });
  cleanup(() => Tray.set(null));
  window.on("closePress", ({ reason }) => {
    if (reason === "system") Application.quit();
    else window.hide();
  });
  Application.on("secondInstance", show);

  // Read only once. Subscribing the window factory to every model change
  // would replace the native WebView and interrupt the current session.
  const initial = untracked(state);
  if (initial.fatal) return <Text>{initial.fatal}</Text>;
  // Persist the two independent dimensions. The page absorbs window resizing.
  const widths = signal(initial.widths);
  const measured = [...initial.widths, 0];
  const manage = signal<Management | null>(null);
  effect(() => {
    if (!state().webReady) manage.set(null);
  });
  const settings = signal<number[] | null>(null);
  const configure = () => {
    if (!state().adding && !state().login && !settings() && !manage()) settings.set(measured.slice());
  };
  function resize(sizes: number[]) {
    const pair: [number, number] = [
      clamp(sizes[0], minimum[0], maximum[0]),
      clamp(sizes[1], minimum[1], maximum[1]),
    ];
    widths.set(pair);
    send("resize", pair);
  }
  keymap.bind("ctrl+shift+l", configure);
  keymap.bind("ctrl+n", () => {
    if (!manage() && !settings() && !state().login && !state().adding)
      send("begin", state().webReady || state().connected);
  });
  keymap.bind("ctrl+r", () => {
    if (!state().adding && !manage() && !settings() && !state().login && !state().busy) send("refresh");
  });
  const message = () =>
    state().writeError ||
    state().status ||
    (state().pending && !state().webReady && !state().connected && !state().restoring
      ? "Feedly 有待同步更改"
      : "");
  return (
    <View style={{ flex: 1, backgroundColor: tone().paper }}>
      <View style={{ flex: 1 }}>
        <ResizablePanelGroup
          axis="horizontal"
          handleAccessibilityLabel="调整栏宽"
          handleStyle={{ width: dividerWidth, backgroundColor: tone().edge }}
          handleThumbStyle={{ backgroundColor: tone().accent }}
          handleThumbClass="h-10 w-[3px] opacity-0 group-hover:opacity-60 group-focus-visible:opacity-100 group-active:opacity-100"
          onResize={({ sizes }) => resize(sizes)}
        >
          <ResizablePanel size={widths()[0]} minSize={minimum[0]} maxSize={maximum[0]}>
            <View
              style={{ flex: 1 }}
              onLayout={({ bounds }) => {
                measured[0] = Math.round(bounds.size.width);
              }}
            >
              <Sidebar manage={(target) => manage.set(target)} />
            </View>
          </ResizablePanel>
          <ResizablePanel size={widths()[1]} minSize={minimum[1]} maxSize={maximum[1]}>
            <View
              style={{ flex: 1 }}
              onLayout={({ bounds }) => {
                measured[1] = Math.round(bounds.size.width);
              }}
            >
              <Stories
                manage={(target) => manage.set(target)}
                blocked={!!manage() || !!settings() || state().adding}
              />
            </View>
          </ResizablePanel>
          <ResizablePanel minSize={minimum[2]}>
            <View
              style={{ flex: 1 }}
              onLayout={({ bounds }) => {
                measured[2] = Math.round(bounds.size.width);
              }}
            >
              <Reading />
            </View>
          </ResizablePanel>
        </ResizablePanelGroup>
      </View>
      <View
        style={{
          ...line,
          height: 38,
          paddingHorizontal: 12,
          backgroundColor: tone().inset,
          gap: 12,
        }}
      >
        <Text style={{ flex: 1, fontSize: 13, color: tone().body, numberOfLines: 1 }}>{message()}</Text>
        <If when={!!state().writeError && state().webReady}>
          <Tool
            label={state().pending ? "重试同步" : "刷新核对"}
            compact
            press={() => send("sync")}
            disabled={state().busy || !!state().write}
          />
        </If>
        <Tool label="设置栏宽" compact press={configure} />
        <Tool label="恢复栏宽" compact press={() => resize([228, 338])} />
      </View>
      <If when={state().adding}>
        <AddDialog />
      </If>
      <If when={!!manage() && state().webReady && !state().login}>
        <Sources initial={manage()!} close={() => manage.set(null)} />
      </If>
      <If when={!!settings()}>
        <WidthEditor current={settings()!} apply={resize} close={() => settings.set(null)} />
      </If>
      <If when={state().login && !state().web}>
        <ApiDialog />
      </If>
      <If when={state().web}>
        <WebDialog />
      </If>
    </View>
  );
}

mount(() => (
  <Window
    id="main"
    closeOnPress={false}
    defaultSize={{ width: 1260, height: 820 }}
    minSize={{ width: 980, height: 580 }}
    title="NetNewsWire · Windows"
    restoreBounds
  >
    {Workspace}
  </Window>
));
