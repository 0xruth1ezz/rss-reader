import { Text, View } from "nsh";
import { Input, Select } from "nsh/base";
import { focus, font, lift, line, tone } from "./theme";

export function Tool(p: {
  label: string;
  press: () => void;
  primary?: boolean;
  outline?: boolean;
  selected?: boolean;
  disabled?: boolean;
  grow?: boolean;
  compact?: boolean;
  hint?: string;
  icon?: string;
  id?: string;
}) {
  return (
    <View
      role="button"
      class="focus-visible:outline-2 active:opacity-90 disabled:opacity-50"
      testID={p.id}
      accessibilityLabel={p.hint ?? p.label}
      accessibilityState={{ disabled: !!p.disabled, selected: !!p.selected }}
      hitSlop={3}
      disabled={!!p.disabled}
      onPress={p.press}
      focusVisibleStyle={focus(p.primary ? 2 : -2)}
      style={{
        ...line,
        justifyContent: "center",
        flexGrow: p.grow ? 1 : 0,
        minWidth: 32,
        height: 36,
        paddingHorizontal: p.compact ? 6 : 11,
        borderRadius: 8,
        borderWidth: p.outline ? 1 : 0,
        borderColor: tone().field,
        backgroundColor: p.primary ? tone().accent : p.selected ? tone().select : undefined,
        cursor: p.disabled ? "not-allowed" : "pointer",
      }}
      hoverStyle={{ backgroundColor: p.primary ? tone().deep : tone().hover }}
      activeStyle={{ backgroundColor: p.primary ? tone().deep : tone().pressed }}
    >
      <If when={!!p.icon}>
        <Glyph code={p.icon!} size={17} />
      </If>
      <If when={!p.icon}>
        <Text
          style={{
            fontFamily: font.ui,
            fontSize: 13,
            fontWeight: p.primary || p.selected ? "600" : "500",
            numberOfLines: 1,
            textAlign: "center",
            color: p.primary ? tone().onAccent : p.selected ? tone().accent : tone().ink,
          }}
        >
          {p.label}
        </Text>
      </If>
    </View>
  );
}

export function Field(p: {
  value: string;
  placeholder: string;
  change: (v: string) => void;
  submit?: () => void;
  masked?: boolean;
  borderless?: boolean;
}) {
  return (
    <Input
      value={p.value}
      placeholder={p.placeholder}
      accessibilityLabel={p.placeholder}
      masked={!!p.masked}
      onChange={({ value }) => p.change(value)}
      onSubmit={() => p.submit?.()}
      style={{
        flex: 1,
        height: 36,
        paddingHorizontal: 10,
        fontSize: 14,
        color: tone().ink,
        backgroundColor: tone().well,
        borderColor: tone().field,
        borderWidth: p.borderless ? 0 : 1,
        borderRadius: 8,
      }}
      focusStyle={focus()}
    />
  );
}

export function Glyph(p: { code: string; active?: boolean; size?: number }) {
  return (
    <Text
      style={{
        fontFamily: font.icons,
        width: p.size ?? 16,
        fontSize: p.size ?? 16,
        color: p.active ? tone().accent : tone().muted,
      }}
    >
      {p.code}
    </Text>
  );
}

// Local source identity, shared by subscriptions, timeline and article.
// Never request a tracking pixel or logo from the publisher while browsing.
export function SourceMark(p: { name: string; size?: number }) {
  const size = () => p.size ?? 32;
  const tint = () => {
    let hash = 0;
    for (const character of p.name) hash = (hash * 31 + character.codePointAt(0)!) >>> 0;
    return tone().sources[hash % tone().sources.length];
  };
  return (
    <View
      style={{
        width: size(),
        height: size(),
        borderRadius: size() / 2,
        alignItems: "center",
        justifyContent: "center",
        backgroundColor: tone().icon,
        ...lift(3),
      }}
    >
      <Text
        style={{
          fontFamily: font.ui,
          color: tint(),
          fontWeight: "700",
          fontSize: Math.round(size() * 0.55),
          numberOfLines: 1,
        }}
      >
        {Array.from(p.name.trim())[0]?.toUpperCase() || "•"}
      </Text>
    </View>
  );
}

export function FilterMenu(p: {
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
