import { computed, effect, type JSX, signal, Text, View } from "nsh";
import { ContextMenu, Menu, MenuItem, MenuSeparator } from "nsh/base";
import { send, state, type Filter, type Management } from "./store";
import { Glyph } from "./Controls";
import { focus, line, tone } from "./theme";

function Item(p: { label: string; run: () => void; disabled?: boolean; danger?: boolean }) {
  return (
    <MenuItem
      accessibilityLabel={p.label}
      onSelect={p.run}
      disabled={!!p.disabled}
      destructive={!!p.danger}
      class="hover:bg-black/10 focus:bg-black/10 disabled:opacity-50"
      style={{ ...line, height: 34, borderRadius: 6, paddingHorizontal: 12 }}
    >
      <Text style={{ fontSize: 14, color: p.danger ? tone().error : tone().body }}>{p.label}</Text>
    </MenuItem>
  );
}

const menuStyle = () => ({
  width: 202,
  padding: 5,
  borderWidth: 1,
  borderColor: tone().rule,
  borderRadius: 10,
  backgroundColor: tone().paper,
});

export function FeedlyMenu(p: { manage: (target: Management) => void }) {
  const locked = () => state().busy || !!state().write;
  const open = signal(false);
  const connected = computed(() => state().webReady || state().connected);
  // A session change can replace an item under the pointer with "Disconnect".
  effect(() => {
    connected();
    open.set(false);
  });
  return (
    <Menu
      open={open()}
      onOpenChange={({ open: next }) => open.set(next)}
      presentation="popover"
      align="end"
      offset={4}
      margin={8}
      popupStyle={menuStyle()}
      trigger={
        <View
          role="button"
          accessibilityLabel="Feedly 选项"
          hitSlop={3}
          focusVisibleStyle={focus()}
          hoverStyle={{ backgroundColor: tone().hover }}
          activeStyle={{ backgroundColor: tone().pressed }}
          style={{
            ...line,
            justifyContent: "center",
            width: 32,
            height: 36,
            borderRadius: 8,
            backgroundColor: open() ? tone().select : undefined,
            cursor: "pointer",
          }}
        >
          <Glyph code={"\uE712"} size={17} />
        </View>
      }
    >
      <If when={state().webReady}>
        <Item label="管理订阅源" run={() => p.manage({})} />
        <Item label="发现订阅源" run={() => p.manage({ page: "discover" })} />
      </If>
      <If when={connected()}>
        <Item label="添加 Feedly 订阅" disabled={locked()} run={() => send("begin", true)} />
        <MenuSeparator style={{ height: 1, marginVertical: 4, backgroundColor: tone().rule }} />
        <Item label="同步 Feedly" disabled={locked()} run={() => send("sync")} />
        <If when={state().legacy}>
          <Item label="同步旧标记" disabled={locked()} run={() => send("importMarks")} />
        </If>
        <MenuSeparator style={{ height: 1, marginVertical: 4, backgroundColor: tone().rule }} />
      </If>
      <If when={state().web || state().connected}>
        <Item label="断开" disabled={state().busy} run={() => send("disconnect")} />
      </If>
      <If when={state().cached}>
        <Item label="清除 Feedly 缓存" danger disabled={state().busy} run={() => send("forget")} />
      </If>
    </Menu>
  );
}

// Use the row under the pointer, even if a different stream is being read.
export function SourceMenu(p: {
  title: string;
  remote: boolean;
  source?: string;
  group?: string;
  collapsed?: boolean;
  manage: (target: Management) => void;
  children: JSX.Element;
}) {
  const folder = () => !p.source;
  const id = () => p.source || p.group || "";
  const favorite = () => state().catalog.favorites.includes(id());
  const web = () => p.remote && state().webReady && !!id();
  const locked = () => state().busy || !!state().write;
  const filter = (): Filter =>
    p.source ? { Feed: p.source } : p.group ? { Collection: p.group } : { Folder: [p.remote, p.title] };
  const toggle = () => send("toggleFolder", [p.remote, p.group || p.title]);
  return (
    <ContextMenu margin={8} trigger={<View>{p.children}</View>} popupStyle={menuStyle()}>
      <Item label={folder() ? "查看文件夹" : "查看文章"} run={() => send("filter", filter())} />
      <If when={folder()}>
        <Item label={p.collapsed ? "展开文件夹" : "收起文件夹"} run={toggle} />
        <Item
          label="添加到此文件夹"
          disabled={locked() || (p.remote && !state().webReady && !state().connected)}
          run={() => send("begin", [p.remote, p.title])}
        />
      </If>
      <If when={web()}>
        <Item
          label="更新文章"
          disabled={state().stream?.change.action.id === id()}
          run={() => send("manage", { op: "loadStream", id: id() })}
        />
        <Item
          label="全部标为已读"
          disabled={locked()}
          run={() => send("manage", { op: "readStream", id: id(), days: 0 })}
        />
        <Item
          label={favorite() ? "取消收藏" : "收藏"}
          disabled={locked()}
          run={() => send("manage", { op: "favorite", id: id(), enabled: !favorite() })}
        />
        <Item
          label={folder() ? "管理文件夹" : "重命名或移动"}
          run={() =>
            p.manage(folder() ? { page: "folders", folder: p.group } : { key: p.source, origin: p.group })
          }
        />
        <MenuSeparator style={{ height: 1, marginVertical: 4, backgroundColor: tone().rule }} />
        <If when={!!p.source && !!p.group}>
          <Item
            label="从此文件夹移除"
            danger
            disabled={locked()}
            run={() => send("manage", { op: "assign", keys: [id()], from: p.group!, to: [] })}
          />
        </If>
        <Item
          label={folder() ? "删除文件夹" : "取消关注"}
          danger
          disabled={locked()}
          run={() =>
            send("manage", folder() ? { op: "deleteFolder", id: id() } : { op: "unfollow", keys: [id()] })
          }
        />
      </If>
      <If when={!web() && (!p.remote || state().connected)}>
        <Item label="全部标为已读" disabled={locked()} run={() => send("markScope", filter())} />
        <If when={!!p.source}>
          <If when={!p.remote}>
            <Item label="编辑订阅源" disabled={locked()} run={() => send("edit", id())} />
          </If>
          <Item
            label={p.remote ? "从此文件夹移除" : "取消订阅"}
            danger
            disabled={locked()}
            run={() => send("remove", id())}
          />
        </If>
      </If>
    </ContextMenu>
  );
}
