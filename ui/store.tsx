import { nativeModule } from "nsh";

export type Filter =
  | "All"
  | "Today"
  | "Unread"
  | "Starred"
  | { Account: boolean }
  | { Folder: [boolean, string] }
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
interface Model {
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
  write: { ticket: number; change: { kind: "mark" | "subscription" } } | null;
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
  toggleFolder: [boolean, string];
  scope: ReadScope;
  refresh: null;
  filter: Filter;
  query: string;
  select: number;
  read: null;
  star: null;
  all: null;
  begin: boolean;
  cancel: null;
  add: [string, string];
  edit: string;
  remove: string;
  opml: boolean;
  importMarks: null;
  forget: null;
  web: null;
  hide: null;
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
