import { nativeModule } from "nsh";

export type Filter =
  | "All"
  | "Today"
  | "Unread"
  | "Starred"
  | { Account: boolean }
  | { Folder: [boolean, string] }
  | { Collection: string }
  | { Feed: string };
export type Feed = {
  key: string;
  name: string;
  folder: string;
  remote: boolean;
  unread: number;
  collapsed: boolean;
  error: string;
};
export type Summary = {
  id: number;
  title: string;
  body: string;
  source: string;
  date: string;
  time: number;
  star: boolean;
  read: boolean;
};
export type Article = Summary & { html: string; url: string; byline: string };
export type ReadScope = "All" | "Unread" | "Read";
export type Group = { id: string; name: string; keys: string[]; collapsed: boolean };
export type SourceHit = { key: string; title: string; website: string };
export type Management = {
  page?: "feeds" | "folders" | "discover" | "more";
  key?: string;
  origin?: string;
  folder?: string;
};
export type ToolResult =
  | { kind: "newsletter"; email: string }
  | { kind: "mutes"; id: string; items: [string, string][] }
  | { kind: "teams"; groups: { id: string; label: string; feeds: [string, string][] }[] };
export type Operation =
  | { op: "website"; id: string; title: string; url: string; selector: string }
  | { op: "newsletter"; id: string; title: string }
  | { op: "aiFeed"; id: string; title: string; query: string; scope: string }
  | { op: "mutes"; id: string; term?: string; remove?: string }
  | { op: "teams" }
  | { op: "teamSource"; id: string; key: string; add: boolean }
  | { op: "keyword"; query: string }
  | { op: "create"; label: string }
  | { op: "renameFolder"; id: string; label: string }
  | { op: "deleteFolder"; id: string }
  | { op: "rename"; key: string; title: string }
  | { op: "assign"; keys: string[]; from: string | null; to: string[] }
  | { op: "organize"; keys: string[]; to: string[] }
  | { op: "unfollow"; keys: string[] }
  | { op: "readStream"; id: string; days: number }
  | { op: "favorite"; id: string; enabled: boolean }
  | { op: "reorder"; id: string; down: boolean; favorites: boolean }
  | { op: "refreshCatalog" }
  | { op: "loadStream"; id: string }
  | { op: "showEmpty"; enabled: boolean }
  | { op: "alphabetize" }
  | { op: "similar"; key: string }
  | { op: "search"; query: string };
interface Model {
  toolResult: ToolResult | null;
  catalog: {
    show_empty: boolean;
    groups: Group[];
    favorites: string[];
    order: string[];
    details: Record<
      string,
      { website: string; state: string; updated: number; reads: number | null; velocity: number | null }
    >;
  };
  unreadSources: boolean;
  hits: SourceHit[] | null;
  fatal?: string;
  scope: ReadScope;
  filter: Filter;
  query: string;
  busy: boolean;
  status: string;
  adding: boolean;
  editing: string | null;
  draft: string;
  folder: string;
  remote: boolean;
  login: boolean;
  web: boolean;
  webReady: boolean;
  write: { ticket: number; generation: number; change: { kind: "mark" | "subscription" | "manage" } } | null;
  stream: { ticket: number; generation: number; change: { action: { id: string } } } | null;
  streamError: [string, string] | null;
  writeError: string;
  pending: boolean;
  legacy: boolean;
  profile: string | null;
  restoring: boolean;
  notice: string;
  load: [number, string];
  connected: boolean;
  renewable: boolean;
  cached: boolean;
  oauth: boolean;
  widths: [number, number];
}
interface Actions {
  manage: Operation;
  unreadSources: boolean;
  feedlyOpml: boolean;
  collapseGroups: boolean;
  toggleFolder: [boolean, string];
  scope: ReadScope;
  refresh: null;
  filter: Filter;
  query: string;
  select: number;
  read: null;
  star: null;
  all: null;
  markScope: Filter;
  begin: boolean | [boolean, string];
  cancel: null;
  add: [string, string];
  edit: string;
  remove: string;
  opml: boolean;
  importMarks: null;
  forget: null;
  web: null;
  disconnect: null;
  sync: null;
  api: null;
  dismiss: null;
  token: string;
  authorized: number;
  webEvent: [string, unknown];
  open: string;
  resize: [number, number];
}
interface ReaderApi {
  logo(): string;
  model(fixture: string): Promise<() => Model>;
  rows(): Promise<() => Summary[]>;
  article(): Promise<() => Article | null>;
  feeds(): Promise<() => Feed[]>;
  dispatch(name: string, value: unknown): void;
}
const { Reader } = nativeModule<{ Reader: ReaderApi }>("reader/store");
export const state = await Reader.model((globalThis as { __fixture?: string }).__fixture ?? "");
export const rows = await Reader.rows();
export const article = await Reader.article();
export const feeds = await Reader.feeds();
export function send<K extends keyof Actions>(name: K, ...args: Actions[K] extends null ? [] : [Actions[K]]) {
  Reader.dispatch(name, args[0] ?? null);
}
export const logo = Reader.logo();
